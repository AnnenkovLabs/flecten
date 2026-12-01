import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PromptStability } from "../../src/app/prompt-stability";
import type { SystemPrompt } from "../../src/app/session-config";
import { HarnessConfigSchema } from "../../src/config/schema";
import { createCompactionState } from "../../src/context";
import { applyToolOutputBudgets, compactContextIfNeeded } from "../../src/core/loop/context";
import { runLoop } from "../../src/core/loop/loop";
import {
  microcompactMessages,
  PRUNE_MINIMUM_TOKENS,
  PRUNE_PROTECT_TOKENS,
} from "../../src/core/loop/microcompact";
import {
  checkStablePrefix,
  effectiveWorkingSetLimit,
  resetStablePrefix,
} from "../../src/core/loop/prefix-guard";
import { streamAssistant } from "../../src/core/loop/stream";
import type { LoopEvent, LoopOptions } from "../../src/core/loop/types";
import { parsePageCommand } from "../../src/core/pages/control";
import { PageRuntime } from "../../src/core/pages/runtime";
import { PageWriter } from "../../src/core/pages/writer";
import type { Message } from "../../src/core/types";
import type { ModelEvent, ModelProvider, ModelRequest } from "../../src/providers/types";
import { pageSink } from "../../src/store/pages";
import { sessionPaths } from "../../src/store/paths";
import { builtinTools } from "../../src/tools/builtin";
import { contextTool } from "../../src/tools/context/run";
import { readTool } from "../../src/tools/read/tool";
import { ToolRegistry } from "../../src/tools/registry";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((d) => rm(d, { recursive: true, force: true })));
});

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

async function makeTempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-echelon-"));
  dirs.push(dir);
  return dir;
}

function baseOptions(cwd: string, overrides: Partial<LoopOptions> = {}): LoopOptions {
  return {
    provider: {
      id: "stub",
      model: "stub-1",
      async *stream(): AsyncIterable<ModelEvent> {
        yield { type: "done", reason: "end" };
      },
    },
    tools: new ToolRegistry(builtinTools(), { limits }),
    system: "system prompt",
    signal: new AbortController().signal,
    emit: () => undefined,
    compactionState: createCompactionState(),
    maxTurns: 4,
    maxTokens: 1000,
    contextWindow: 100_000,
    reserveTokens: 1_000,
    continuations: 1,
    parallelTools: true,
    toolContext: {
      sessionId: "s-echelon",
      cwd,
      logDir: join(cwd, ".flecten", "logs"),
      limits,
      reads: new ReadTracker(),
    },
    ...overrides,
  };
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

describe("P0 fixes", () => {
  test("P0#1 microcompact clears ReadTracker shown ranges when tools are pruned", async () => {
    const cwd = await makeTempDir();
    const reads = new ReadTracker();
    const file = join(cwd, "a.ts");
    await writeFile(file, "line1\nline2\n");
    reads.record(file, "line1\nline2\n");
    reads.markRangeShown(file, 1, 2, "line1\nline2\n");
    expect(reads.wasRangeShown(file, 1, 2, "line1\nline2\n")).toBe(true);

    const messages: Message[] = [
      { role: "user", content: "work" },
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: "old-1", name: "read", args: { path: file } }],
      },
      { role: "tool", toolCallId: "old-1", name: "read", content: "A".repeat(3_600) },
    ];
    // Simulate turn 1 where old-1 was accepted into context as already budgeted.
    await applyToolOutputBudgets(messages, {
      contextWindow: 30_000,
      reserveTokens: 100,
      usedTokens: 50,
      logDir: join(cwd, "logs"),
    });
    messages.push(...toolTurns(6, 800, "r"));
    const res = await compactContextIfNeeded(
      messages,
      baseOptions(cwd, {
        tools: new ToolRegistry([], { limits }),
        contextWindow: 30_000,
        workingSetTokens: 2_000,
        reserveTokens: 100,
        toolContext: { sessionId: "s1", cwd, logDir: join(cwd, "logs"), limits, reads },
      }),
    );
    expect(res.compacted).toBe(false);
    expect(reads.wasRangeShown(file, 1, 2, "line1\nline2\n")).toBe(false);
  });

  test("P0#2 applyToolOutputBudgets uses pre-batch usedTokens and updates incrementally", async () => {
    const cwd = await makeTempDir();
    const bigFile = "export const line = 1;\n".repeat(400);
    const messages: Message[] = [
      { role: "user", content: "read a large file" },
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: "c1", name: "read", args: { path: "big.ts" } }],
      },
      { role: "tool", toolCallId: "c1", name: "read", content: bigFile },
    ];
    await applyToolOutputBudgets(messages, {
      contextWindow: 4_000,
      reserveTokens: 1_000,
      usedTokens: 500,
      pendingCalls: 1,
      logDir: join(cwd, "logs"),
    });
    const out = messages[2]?.role === "tool" ? messages[2].content : "";
    expect(out.length).toBeGreaterThan(200);
    expect(out).toContain("export const line = 1;");
  });

  test("P0#3 reasoning-only zero-tool turn triggers CONTINUE_EMPTY and plain skips protocol/summary", async () => {
    const cwd = await makeTempDir();
    const events: LoopEvent[] = [];
    let call = 0;
    const provider: ModelProvider = {
      id: "reasoning-only",
      model: "r1",
      async *stream(): AsyncIterable<ModelEvent> {
        call += 1;
        if (call === 1) {
          yield { type: "reasoning", delta: "still thinking internally" };
          yield { type: "done", reason: "end" };
          return;
        }
        yield { type: "text", delta: "<summary>ignored tag</summary>" };
        yield { type: "done", reason: "end" };
      },
    };
    const result = await runLoop(
      "hi",
      baseOptions(cwd, {
        provider,
        responseFormat: "plain",
        continuations: 1,
        maxTurns: 4,
        emit: (e) => events.push(e),
      }),
    );
    expect(call).toBe(2);
    expect(result.stopReason).toBe("end");
    expect(events.some((e) => e.type === "turn.finished" && e.reason === "continue_empty")).toBe(
      true,
    );
    expect(events.some((e) => e.type === "turn.finished" && e.reason === "continue_protocol")).toBe(
      false,
    );
    expect(result.done).toBeUndefined();
  });
});

describe("Prefix-cache stability engine", () => {
  test("PromptStability freezes active session system prompt across beforeRun git drift", () => {
    const tools = new ToolRegistry([], { limits });
    const makePrompt = (gitLine: string, extraStatic = ""): SystemPrompt => ({
      system: `STATIC${extraStatic}\n\n# Environment\n${gitLine}`,
      systemParts: [
        { text: `STATIC${extraStatic}` },
        { text: `# Environment\n${gitLine}`, dynamic: true },
      ],
      stamp: {
        version: "v1",
        base: "b1",
        hash: gitLine,
        tokens: 10,
        maxTokens: 100,
        overBudget: false,
        parts: [],
      },
    });
    const p1 = makePrompt("branch: main");
    const p2 = makePrompt("branch: feat/new");
    const p3 = makePrompt("branch: feat/new", "\nNEW_SKILL");
    const stability = new PromptStability(p1, tools);
    stability.note(
      { type: "session.started", sessionId: "s1", provider: "p", model: "m", prompt: "hi" },
      p1,
    );
    expect(stability.beginRefresh(p2, tools, false)).toBe(false);
    expect(stability.resolve("s1", p2, false)).toBe(p1);
    expect(stability.beginRefresh(p3, tools, false)).toBe(true);
    expect(stability.resolve("s1", p3, true)).toBe(p3);
  });

  test("streamAssistant attaches ephemeral:true to dictionary and passes toolAliases", async () => {
    const cwd = await makeTempDir();
    const seen: ModelRequest[] = [];
    const provider: ModelProvider = {
      id: "spy",
      model: "m",
      async *stream(req) {
        seen.push(req);
        yield { type: "done", reason: "end" };
      },
    };
    await streamAssistant(
      [{ role: "user", content: "use dictionary" }],
      baseOptions(cwd, {
        provider,
        dictionary: {
          observe: () => undefined,
          delivery: async () => ({ role: "user", content: "Dictionary note" }),
        } as unknown as NonNullable<LoopOptions["dictionary"]>,
      }),
      { input: 0, output: 0, cached: 0 },
      () => undefined,
    );
    const req = seen[0];
    expect(
      (req as unknown as { toolAliases?: Record<string, string> })?.toolAliases?.read_file,
    ).toBe("read");
    const dictMsg = req?.messages.at(-1) as Message & { ephemeral?: boolean };
    expect(dictMsg.content).toBe("Dictionary note");
    expect(dictMsg.ephemeral).toBe(true);
  });

  test("checkStablePrefix detects mid-page drift even when pageStart === 0", () => {
    const events: LoopEvent[] = [];
    const messages: Message[] = [
      { role: "user", content: "task" },
      { role: "assistant", content: "step 1", reasoning: "", toolCalls: [] },
      { role: "user", content: "follow-up", synthetic: true },
    ];
    checkStablePrefix(messages, "sys", (e) => events.push(e));
    messages[1] = { role: "assistant", content: "mutated step 1", reasoning: "", toolCalls: [] };
    checkStablePrefix(messages, "sys", (e) => events.push(e));
    expect(events.some((e) => e.type === "notice.applied" && e.text.includes("drifted"))).toBe(
      true,
    );
    resetStablePrefix(messages);
  });
});

describe("Working-set ceiling, hysteresis microcompact, warm compaction, rewind", () => {
  test("schema accepts workingSetTokens and 1M models default to 140k working set", () => {
    const parsed = HarnessConfigSchema.parse({
      context: { window: 1_000_000, workingSetTokens: 150_000 },
    });
    expect(parsed.context.workingSetTokens).toBe(150_000);
    expect(effectiveWorkingSetLimit(1_000_000, 16_000)).toBe(140_000);
    expect(effectiveWorkingSetLimit(1_000_000, 16_000, 300_000)).toBe(300_000);
    expect(effectiveWorkingSetLimit(200_000, 16_000)).toBe(184_000);
  });

  test("proactive microcompact enforces 36k protection and 20k minimum hysteresis", async () => {
    const cwd = await makeTempDir();
    const logDir = join(cwd, "logs");
    expect(PRUNE_PROTECT_TOKENS).toBe(36_000);
    expect(PRUNE_MINIMUM_TOKENS).toBe(20_000);

    const small: Message[] = [
      { role: "user", content: "w" },
      ...toolTurns(1, 40_000, "o"),
      ...toolTurns(6, 26_000, "n"),
    ];
    const r1 = await microcompactMessages(small, logDir, { mode: "proactive" });
    expect(r1.prunedTools).toBe(0);
    expect(r1.reclaimableTokens).toBeLessThan(PRUNE_MINIMUM_TOKENS);

    const big: Message[] = [
      { role: "user", content: "w" },
      ...toolTurns(1, 100_000, "o"),
      ...toolTurns(6, 26_000, "n"),
    ];
    const r2 = await microcompactMessages(big, logDir, { mode: "proactive" });
    expect(r2.prunedTools).toBe(1);
    expect(big[2]?.role === "tool" ? big[2].content : "").toContain("[microcompacted:");
  });

  test("warm auto-compaction tries in-context summary with tools + toolChoice:none before cold fallback", async () => {
    const cwd = await makeTempDir();
    const requests: ModelRequest[] = [];
    const provider: ModelProvider = {
      id: "warm",
      model: "w1",
      async *stream(req) {
        requests.push(structuredClone(req));
        yield {
          type: "text",
          delta: JSON.stringify({
            progress: "warm summary ok",
            locations: "src/a.ts",
            instructions: "keep cache",
            nextSteps: "continue",
            risks: "none",
          }),
        };
        yield { type: "done", reason: "end" };
      },
    };
    const writer = new PageWriter({
      provider,
      maxOutputTokens: 1000,
      contextWindow: 100_000,
      sink: pageSink(sessionPaths(cwd, "s-warm")),
    });
    const messages: Message[] = [
      { role: "user", content: "first ".repeat(600) },
      { role: "assistant", content: "reply ".repeat(600), reasoning: "", toolCalls: [] },
      { role: "user", content: "second" },
    ];
    const res = await compactContextIfNeeded(
      messages,
      baseOptions(cwd, {
        provider,
        tools: new ToolRegistry([readTool()], { limits }),
        pageWriter: writer,
        contextWindow: 100_000,
        workingSetTokens: 1_800,
        reserveTokens: 100,
      }),
    );
    expect(res.compacted).toBe(true);
    expect(requests.length).toBe(1);
    expect(requests[0]?.toolChoice).toBe("none");
    expect(requests[0]?.tools.length).toBeGreaterThan(0);
    expect(requests[0]?.promptCacheKey).toBe("flecten:s-echelon");
    expect(messages[0]?.content).toContain("warm summary ok");
  });

  test("context op:rewind keeps active page open, leaves disk untouched, and resets prefix", async () => {
    const cwd = await makeTempDir();
    expect(parsePageCommand({ op: "rewind", summary: "Dead end", next: "Try B" }).success).toBe(
      true,
    );
    const messages: Message[] = [];
    const reads = new ReadTracker();
    reads.markRangeShown(join(cwd, "a.ts"), 1, 10, "body");
    let step = 0;
    const provider: ModelProvider = {
      id: "rewind",
      model: "rw",
      async *stream() {
        step += 1;
        if (step === 1)
          yield {
            type: "tool_call",
            id: "b1",
            name: "context",
            args: { op: "begin", title: "Auth", objective: "Fix auth" },
          };
        else if (step === 2)
          yield { type: "tool_call", id: "r1", name: "read", args: { path: "nope.ts" } };
        else if (step === 3)
          yield {
            type: "tool_call",
            id: "rw1",
            name: "context",
            args: { op: "rewind", summary: "Wrong branch", next: "Inspect real.ts" },
          };
        else {
          yield { type: "text", delta: "Back on track" };
          yield { type: "done", reason: "end" };
          return;
        }
        yield { type: "done", reason: "tool_use" };
      },
    };
    const tools = new ToolRegistry([...builtinTools(), contextTool], { limits });
    const res = await runLoop(
      "Fix auth",
      baseOptions(cwd, {
        role: "worker",
        responseFormat: "plain",
        provider,
        tools,
        messages,
        maxTurns: 6,
        toolContext: { sessionId: "s-rw", cwd, logDir: join(cwd, "logs"), limits, reads },
      }),
    );
    expect(res.stopReason).toBe("end");
    expect(
      messages.some((m) => m.content.includes("[Context Rewound]\nSummary: Wrong branch")),
    ).toBe(true);
    expect(messages.some((m) => m.role === "tool" && m.toolCallId === "r1")).toBe(false);
    expect(new PageRuntime(messages).active()).toEqual({ title: "Auth", objective: "Fix auth" });
    expect(reads.wasRangeShown(join(cwd, "a.ts"), 1, 10, "body")).toBe(false);
  });
});
