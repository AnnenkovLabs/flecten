import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createCompactionState } from "../../src/context";
import { applyToolOutputBudgets, compactContextIfNeeded } from "../../src/core/loop/context";
import { lastEffort } from "../../src/core/loop/context-messages";
import { applyContextRewind } from "../../src/core/loop/context-rewind";
import { runLoop } from "../../src/core/loop/loop";
import type { LoopEvent, LoopOptions } from "../../src/core/loop/types";
import { PageRuntime } from "../../src/core/pages/runtime";
import { PageWriter } from "../../src/core/pages/writer";
import { SessionCompaction } from "../../src/core/session/compaction";
import { mapLoopEvent } from "../../src/core/session/loop-events";
import { isPersistentEvent } from "../../src/core/session/persistence";
import type { Event, Message } from "../../src/core/types";
import { eventSchema } from "../../src/core/types/event-schema";
import type { ModelEvent, ModelProvider, ModelRequest } from "../../src/providers/types";
import { validateEnvelope, withEnvelope } from "../../src/store/events/envelope";
import { replayMessages } from "../../src/store/events/replay";
import { pageSink } from "../../src/store/pages";
import { sessionPaths } from "../../src/store/paths";
import { builtinTools } from "../../src/tools/builtin";
import { contextTool } from "../../src/tools/context/run";
import { readTool } from "../../src/tools/read/tool";
import { ToolRegistry } from "../../src/tools/registry";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

const VALID_SUMMARY = JSON.stringify({
  progress: "warm summary ok",
  locations: "src/app.ts",
  instructions: "preserve cache",
  nextSteps: "continue work",
  risks: "none",
});

async function makeTempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-cache-rewind-"));
  dirs.push(dir);
  return dir;
}

function toolTurns(count: number, chars: number, idPrefix: string): Message[] {
  const out: Message[] = [];
  for (let i = 0; i < count; i += 1) {
    const id = `${idPrefix}-${i}`;
    out.push(
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id, name: "read", args: { path: `f${i}.ts` } }],
      },
      { role: "tool", toolCallId: id, name: "read", content: "R".repeat(chars) },
    );
  }
  return out;
}

function makeOptions(cwd: string, overrides: Partial<LoopOptions> = {}): LoopOptions {
  return {
    provider: {
      id: "stub",
      model: "stub-1",
      async *stream(): AsyncIterable<ModelEvent> {
        yield { type: "done", reason: "end" };
      },
    },
    tools: new ToolRegistry([readTool()], { limits }),
    system: "system prompt",
    signal: new AbortController().signal,
    emit: () => undefined,
    compactionState: createCompactionState(),
    maxTurns: 6,
    maxTokens: 1000,
    contextWindow: 100_000,
    reserveTokens: 1_000,
    continuations: 0,
    parallelTools: true,
    toolContext: {
      sessionId: "s-cache",
      cwd,
      logDir: join(cwd, "logs"),
      limits,
      reads: new ReadTracker(),
    },
    ...overrides,
  };
}

describe("KV-cache preservation during compaction", () => {
  test("3.2 + 3.3: skips microcompact when reclaimable tokens are below hysteresis floor or insufficient to avoid full compaction", async () => {
    const cwd = await makeTempDir();
    const requests: ModelRequest[] = [];
    const provider: ModelProvider = {
      id: "warm",
      model: "w1",
      async *stream(req) {
        requests.push(structuredClone(req));
        yield { type: "text", delta: VALID_SUMMARY };
        yield { type: "done", reason: "end" };
      },
    };
    const writer = new PageWriter({
      provider,
      maxOutputTokens: 1000,
      contextWindow: 100_000,
      sink: pageSink(sessionPaths(cwd, "s-no-bust")),
    });

    // Old tool output is ~1,000 tokens (reclaimable ~880), but total estimate is ~8,000 vs limit 5,000.
    // Reclaiming 880 neither meets headroom nor avoids full compaction, so warm summary must see intact prefix.
    const oldBody = `OLD_TOOL_PREFIX_${"A".repeat(4_000)}`;
    const messages: Message[] = [
      { role: "user", content: "initial request" },
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: "old-1", name: "read", args: { path: "old.ts" } }],
      },
      { role: "tool", toolCallId: "old-1", name: "read", content: oldBody },
      ...toolTurns(6, 4_000, "recent"),
      { role: "user", content: "next step" },
    ];

    const res = await compactContextIfNeeded(
      messages,
      makeOptions(cwd, {
        provider,
        pageWriter: writer,
        contextWindow: 100_000,
        workingSetTokens: 5_000,
        reserveTokens: 500,
      }),
    );

    expect(res.compacted).toBe(true);
    expect(requests).toHaveLength(1);
    const oldInWarm = requests[0]?.messages.find(
      (msg) => msg.role === "tool" && msg.toolCallId === "old-1",
    );
    expect(oldInWarm?.role === "tool" && oldInWarm.content).toBe(oldBody);
  });

  test("3.3: Anthropic warm summary marks prompt ephemeral and omits toolChoice and responseFormat", async () => {
    const cwd = await makeTempDir();
    const requests: ModelRequest[] = [];
    const provider: ModelProvider = {
      id: "anthropic-messages",
      model: "claude-sonnet-4-5",
      async *stream(req) {
        requests.push(structuredClone(req));
        yield { type: "text", delta: `\`\`\`json\n${VALID_SUMMARY}\n\`\`\`` };
        yield { type: "done", reason: "end" };
      },
    };
    const writer = new PageWriter({
      provider,
      maxOutputTokens: 1000,
      contextWindow: 100_000,
      sink: pageSink(sessionPaths(cwd, "s-anth")),
    });
    const messages: Message[] = [
      { role: "user", content: "first ".repeat(600) },
      {
        role: "assistant",
        content: "reply ".repeat(600),
        reasoning: "",
        toolCalls: [],
        providerData: { kind: "anthropic", blocks: [{ type: "text", text: "reply" }] },
      },
      { role: "user", content: "second" },
    ];

    const res = await compactContextIfNeeded(
      messages,
      makeOptions(cwd, {
        provider,
        pageWriter: writer,
        contextWindow: 100_000,
        workingSetTokens: 1_800,
        reserveTokens: 100,
      }),
    );

    expect(res.compacted).toBe(true);
    expect(requests).toHaveLength(1);
    expect(requests[0]?.toolChoice).toBeUndefined();
    expect(requests[0]?.responseFormat).toBeUndefined();
    expect(requests[0]?.tools.length).toBeGreaterThan(0);
    const tail = requests[0]?.messages.at(-1);
    expect(tail?.role).toBe("user");
    expect(tail?.role === "user" && tail.ephemeral).toBe(true);
    expect(messages[0]?.content).toContain("warm summary ok");
  });

  test("3.3: compactIdle passes provider, systemParts, reasoning, and variant for warm summary", async () => {
    const cwd = await makeTempDir();
    const requests: ModelRequest[] = [];
    const provider: ModelProvider = {
      id: "warm-idle",
      model: "w-idle",
      async *stream(req) {
        requests.push(structuredClone(req));
        yield { type: "text", delta: VALID_SUMMARY };
        yield { type: "done", reason: "end" };
      },
    };
    const compaction = new SessionCompaction({
      provider,
      system: "STATIC_PART\n\nDYNAMIC_PART",
      systemParts: [{ text: "STATIC_PART" }, { text: "DYNAMIC_PART", dynamic: true }],
      maxOutputTokens: 1200,
      reasoning: "high",
      variant: "fast",
      tools: new ToolRegistry([readTool()], { limits }),
      context: { window: 50_000, reserve: 1_000 },
      logDir: () => join(cwd, "logs"),
    });
    const history: Message[] = [
      { role: "user", content: "Explain ".repeat(200) },
      { role: "assistant", content: "Details ".repeat(200), reasoning: "", toolCalls: [] },
      { role: "user", content: "Next" },
    ];

    const res = await compaction.compactIdle("s-idle", history, { focus: "cache" }, () => {});
    expect(res.compacted).toBe(true);
    expect(requests).toHaveLength(1);
    expect(requests[0]?.system).toBe("STATIC_PART");
    expect(requests[0]?.systemDynamic).toBe("DYNAMIC_PART");
    expect(requests[0]?.reasoning).toBe("high");
    expect(requests[0]?.variant).toBe("fast");
    expect(requests[0]?.tools.length).toBeGreaterThan(0);
    expect(requests[0]?.messages.at(-1)?.content).toContain("Focus the summary on: cache");
  });
});

describe("Reload budgeting and durable context rewind", () => {
  test("3.4.6b: reloaded prior-turn tool messages are not retroactively trimmed by applyToolOutputBudgets", async () => {
    const cwd = await makeTempDir();
    const hugePrior = "PRIOR_LINE\n".repeat(4_000);
    const hugeTrailing = "TRAILING_LINE\n".repeat(4_000);
    // Simulate reload: fresh object instances never seen by budgetedToolMessages WeakSet.
    const reloaded: Message[] = structuredClone([
      { role: "user", content: "investigate" },
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: "prior-1", name: "read", args: { path: "a.ts" } }],
      },
      { role: "tool", toolCallId: "prior-1", name: "read", content: hugePrior },
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: "tail-1", name: "read", args: { path: "b.ts" } }],
      },
      { role: "tool", toolCallId: "tail-1", name: "read", content: hugeTrailing },
    ]);

    const trimmed = await applyToolOutputBudgets(reloaded, {
      contextWindow: 10_000,
      reserveTokens: 1_000,
      usedTokens: 7_500,
      logDir: join(cwd, "logs"),
    });

    expect(trimmed).toBe(1);
    expect(reloaded[2]?.role === "tool" && reloaded[2].content).toBe(hugePrior);
    expect(reloaded[4]?.role === "tool" && reloaded[4].content.length).toBeLessThan(
      hugeTrailing.length,
    );
  });

  test("a rewind keeps the last effort level of the messages it drops", () => {
    const messages: Message[] = [
      { role: "user", content: "Fix auth", effort: "low" },
      { role: "user", content: "Continue", synthetic: true, effort: "high" },
      { role: "user", content: "[time]", synthetic: true },
    ];
    applyContextRewind(messages, { summary: "dead end", next: "retry" });
    expect(messages).toHaveLength(2);
    expect(lastEffort(messages)).toBe("high");
  });

  test("3.4.6b: context.rewound persists durably and replayMessages reproduces live rewound history", async () => {
    const cwd = await makeTempDir();
    const loopEvents: LoopEvent[] = [];
    const messages: Message[] = [];
    let step = 0;
    const provider: ModelProvider = {
      id: "rewind-replay",
      model: "rw",
      async *stream() {
        step += 1;
        if (step === 1) {
          yield {
            type: "tool_call",
            id: "b1",
            name: "context",
            args: { op: "begin", title: "Auth", objective: "Fix auth" },
          };
        } else if (step === 2) {
          yield { type: "tool_call", id: "r1", name: "read", args: { path: "wrong.ts" } };
        } else if (step === 3) {
          yield {
            type: "tool_call",
            id: "rw1",
            name: "context",
            args: {
              op: "rewind",
              summary: "Dead end in wrong.ts",
              next: "Inspect auth.ts",
              focus: "token refresh",
            },
          };
        } else {
          yield { type: "text", delta: "Fixed auth.ts" };
          yield { type: "done", reason: "end" };
          return;
        }
        yield { type: "done", reason: "tool_use" };
      },
    };

    const tools = new ToolRegistry([...builtinTools(), contextTool], { limits });
    await runLoop(
      "Fix auth",
      makeOptions(cwd, {
        role: "worker",
        responseFormat: "plain",
        provider,
        tools,
        messages,
        emit: (e) => loopEvents.push(e),
      }),
    );

    const rewoundLoopEvent = loopEvents.find((e) => e.type === "context.rewound");
    expect(rewoundLoopEvent).toEqual({
      type: "context.rewound",
      summary: "Dead end in wrong.ts",
      next: "Inspect auth.ts",
      focus: "token refresh",
    });

    const storedEvents: Event[] = [
      {
        type: "session.started",
        sessionId: "s-rw",
        provider: "rewind-replay",
        model: "rw",
        role: "worker",
        prompt: "Fix auth",
      },
      ...loopEvents.map((e) => mapLoopEvent(e, "s-rw")).filter((e) => isPersistentEvent(e)),
    ];
    expect(storedEvents.some((e) => e.type === "context.rewound")).toBe(true);
    for (const event of storedEvents) {
      eventSchema.parse(event);
      validateEnvelope(withEnvelope(event, 1, "s-rw"));
    }

    const replayed = replayMessages(
      storedEvents.map((event, index) => ({ seq: index + 1, event })),
    ).messages;
    expect(replayed.some((m) => m.role === "tool" && m.toolCallId === "r1")).toBe(false);
    expect(
      replayed.some(
        (m) =>
          m.role === "user" &&
          m.synthetic === true &&
          m.content.includes("[Context Rewound]\nSummary: Dead end in wrong.ts") &&
          m.content.includes("Focus: token refresh"),
      ),
    ).toBe(true);
    expect(new PageRuntime(replayed).active()).toEqual({ title: "Auth", objective: "Fix auth" });
    expect(replayed.at(-1)).toMatchObject({ role: "assistant", content: "Fixed auth.ts" });
  });
});
