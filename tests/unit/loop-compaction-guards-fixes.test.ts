import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { workerTool } from "../../src/app/worker-tool";
import {
  compactMessages,
  createCompactionState,
  PROFILE_4,
  pageStartIndex,
} from "../../src/context";
import { CommandRepeatTracker } from "../../src/core/loop/command-repeat";
import { applyToolOutputBudgets, compactContextIfNeeded } from "../../src/core/loop/context";
import { runLoop } from "../../src/core/loop/loop";
import { microcompactMessages } from "../../src/core/loop/microcompact";
import { stripCompactionToolCall } from "../../src/core/loop/page-compact";
import { detectRepetitionLoop } from "../../src/core/loop/repetition";
import { deliverToolMedia } from "../../src/core/loop/tool-media";
import type { LoopOptions } from "../../src/core/loop/types";
import { continuationPage } from "../../src/core/pages/summary";
import type { Message } from "../../src/core/types";
import type { ModelEvent, ModelProvider, ModelRequest } from "../../src/providers/types";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { repairToolInput } from "../../src/tools/repair";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { infer } from "../../src/twin/inference-core";
import { twinWorkspace } from "../../src/twin/workspace";

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-worker2-loop-"));
  dirs.push(dir);
  return dir;
}

function makeLoopOptions(
  cwd: string,
  provider: ModelProvider,
  messages: Message[],
  overrides: Partial<LoopOptions> = {},
): LoopOptions {
  return {
    provider,
    tools: new ToolRegistry(builtinTools(), { limits }),
    system: "sys",
    messages,
    signal: new AbortController().signal,
    emit: () => undefined,
    maxTurns: 3,
    maxTokens: 1000,
    contextWindow: 50_000,
    reserveTokens: 1000,
    continuations: 0,
    parallelTools: false,
    toolContext: {
      sessionId: "s-test",
      cwd,
      logDir: join(cwd, "logs"),
      limits,
      reads: new ReadTracker(),
    },
    ...overrides,
  };
}

describe("B1: live RAM history pairs tool_use on mid-turn abort or throwing executeCalls", () => {
  test("pushes synthetic interrupted tool results when signal aborts right after streaming tool_calls", async () => {
    const cwd = await tempDir();
    const controller = new AbortController();
    const provider: ModelProvider = {
      id: "stub",
      model: "m1",
      async *stream(): AsyncIterable<ModelEvent> {
        yield { type: "tool_call", id: "call-a", name: "read", args: { path: "a.ts" } };
        yield { type: "tool_call", id: "call-b", name: "read", args: { path: "b.ts" } };
        controller.abort("force-stop");
        yield { type: "done", reason: "tool_use" };
      },
    };
    const messages: Message[] = [];
    const result = await runLoop(
      "inspect files",
      makeLoopOptions(cwd, provider, messages, { signal: controller.signal }),
    );
    expect(result.stopReason).toBe("stopped");
    const toolMsgs = messages.filter((m) => m.role === "tool");
    expect(toolMsgs.map((m) => m.toolCallId)).toEqual(["call-a", "call-b"]);
    expect(toolMsgs.every((m) => m.isError === true)).toBe(true);
    expect(toolMsgs[0]?.content).toContain("interrupted");
  });

  test("pushes synthetic interrupted tool results when executeCalls throws (e.g. hook AbortError)", async () => {
    const cwd = await tempDir();
    const provider: ModelProvider = {
      id: "stub",
      model: "m1",
      async *stream(): AsyncIterable<ModelEvent> {
        yield { type: "tool_call", id: "call-throw", name: "read", args: { path: "a.ts" } };
        yield { type: "done", reason: "tool_use" };
      },
    };
    const messages: Message[] = [];
    await expect(
      runLoop(
        "inspect",
        makeLoopOptions(cwd, provider, messages, {
          hooks: {
            run: async () => {
              throw new Error("AbortError from toolBatch hook");
            },
          },
        }),
      ),
    ).rejects.toThrow("AbortError from toolBatch hook");

    const toolMsgs = messages.filter((m) => m.role === "tool");
    expect(toolMsgs).toHaveLength(1);
    expect(toolMsgs[0]).toMatchObject({ toolCallId: "call-throw", isError: true });
    expect(toolMsgs[0]?.content).toContain("interrupted");
  });
});

describe("B2: bounded isError outputs, overflow recovery, and oversized tail safety", () => {
  test("applyToolOutputBudgets and microcompactMessages bound huge isError tool outputs preserving head and tail", async () => {
    const cwd = await tempDir();
    const logDir = join(cwd, "logs");
    const hugeError = `HEAD_MARKER_123\n${"stack line\n".repeat(6_000)}TAIL_MARKER_999`;
    const messages: Message[] = [
      { role: "user", content: "run build" },
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: "err-1", name: "bash", args: { command: "bun test" } }],
      },
      { role: "tool", toolCallId: "err-1", name: "bash", content: hugeError, isError: true },
    ];
    const trimmed = await applyToolOutputBudgets(messages, {
      contextWindow: 10_000,
      reserveTokens: 1_000,
      usedTokens: 5_000,
      logDir,
    });
    expect(trimmed).toBe(1);
    const out = messages[2]?.role === "tool" ? messages[2].content : "";
    expect(out.length).toBeLessThan(hugeError.length / 4);
    expect(out).toContain("HEAD_MARKER_123");
    expect(out).toContain("TAIL_MARKER_999");
    expect(out).toContain("[full output: ");

    const microMessages: Message[] = [
      { role: "user", content: "work" },
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: "old-err", name: "bash", args: { command: "fail" } }],
      },
      { role: "tool", toolCallId: "old-err", name: "bash", content: hugeError, isError: true },
      ...Array.from({ length: 6 }, (_, i) => ({
        role: "tool" as const,
        toolCallId: `recent-${i}`,
        name: "read",
        content: "ok",
      })),
    ];
    const micro = await microcompactMessages(microMessages, logDir, { mode: "emergency" });
    expect(micro.prunedTools).toBe(1);
    const pruned = microMessages[2]?.role === "tool" ? microMessages[2].content : "";
    expect(pruned).toContain("HEAD_MARKER_123");
    expect(pruned).toContain("TAIL_MARKER_999");
    expect(pruned.length).toBeLessThan(3_000);
  });

  test("pruneOldToolOutputs trims 100KB old error outputs while keeping small errors whole", async () => {
    const hugeError = `ERR_START\n${"x".repeat(80_000)}\nERR_END`;
    let summarized: readonly { role: string; content: string }[] = [];
    const outcome = await compactMessages({
      system: "sys",
      messages: [
        { role: "tool", toolCallId: "e-big", name: "bash", content: hugeError, isError: true },
        { role: "tool", toolCallId: "r-1", name: "read", content: "ok" },
        { role: "user", content: "next" },
      ],
      budget: 100_000,
      reserve: 1_000,
      pageStart: 2,
      keepRecentToolResults: 1,
      oldToolOutputTokens: 100,
      summarize: (old) => {
        summarized = old;
        return "summary";
      },
    });
    expect(outcome.ok).toBe(true);
    if (!outcome.ok) return;
    expect(outcome.pruned).toBe(1);
    expect(summarized[0]?.content.length).toBeLessThan(4_000);
    expect(summarized[0]?.content).toContain("ERR_START");
    expect(summarized[0]?.content).toContain("ERR_END");
  });

  test("single oversized newest message does not crash continuationPage with five fields error", async () => {
    const hugeTail = "Z".repeat(40_000);
    const outcome = await compactMessages({
      system: "system prompt",
      messages: [
        { role: "user", content: "initial request" },
        { role: "assistant", content: "step 1", toolCalls: [] },
        { role: "user", content: hugeTail },
      ],
      budget: 2_000,
      reserve: 200,
      pageStart: 2,
      force: true,
      summarize: (old, ctx) => {
        const page = continuationPage(old, ctx);
        return `Page ${page.page}: ${page.fields.changed}`;
      },
    });
    expect(outcome.ok).toBe(true);
    if (!outcome.ok) return;
    expect(outcome.compacted).toBe(true);
    expect(outcome.messages[0]?.content.length).toBeLessThan(hugeTail.length);

    // Direct continuationPage with ultra-tiny targetTokens also returns cleanly instead of throwing.
    const tiny = continuationPage([{ role: "user", content: "hello" }], {
      profile: PROFILE_4,
      targetTokens: 10,
    });
    expect(tiny.fields.changed.length).toBeGreaterThan(0);
  });

  test("provider overflow with underestimated local estimate forces emergency shrink instead of no-oping", async () => {
    const cwd = await tempDir();
    const bigSingle = `START_USER\n${"content ".repeat(4_000)}\nEND_USER`;
    const messages: Message[] = [{ role: "user", content: bigSingle }];
    const result = await compactContextIfNeeded(messages, {
      system: "sys",
      tools: new ToolRegistry([], { limits }),
      contextWindow: 200_000,
      reserveTokens: 1_000,
      compactionState: createCompactionState(),
      takeCompactionRequest: () => ({ reason: "context_overflow_deep" }),
      signal: new AbortController().signal,
      emit: () => undefined,
      toolContext: { logDir: join(cwd, "logs"), cwd },
    });
    expect(result.compacted).toBe(true);
    expect(messages[0]?.content.length).toBeLessThan(bigSingle.length);
  });
});

describe("B6: stripCompactionToolCall providerData sync and Twin provider_data preservation", () => {
  test("stripCompactionToolCall removes matching blocks for anthropic, openai-responses, and gemini", () => {
    const anthropic: Message[] = [
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [
          { id: "keep-1", name: "read", args: {} },
          { id: "cmp-1", name: "context", args: { op: "compact" } },
        ],
        providerData: {
          kind: "anthropic",
          blocks: [
            { type: "thinking", thinking: "hmm", signature: "sig" },
            { type: "tool_use", id: "keep-1", name: "read", input: {} },
            { type: "tool_use", id: "cmp-1", name: "context", input: {} },
          ],
        },
      },
      { role: "tool", toolCallId: "keep-1", name: "read", content: "ok" },
      { role: "tool", toolCallId: "cmp-1", name: "context", content: "compacting" },
    ];
    stripCompactionToolCall(anthropic, "cmp-1");
    expect(anthropic[0]?.role === "assistant" && anthropic[0].providerData).toEqual({
      kind: "anthropic",
      blocks: [
        { type: "thinking", thinking: "hmm", signature: "sig" },
        { type: "tool_use", id: "keep-1", name: "read", input: {} },
      ],
    });

    const responses: Message[] = [
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [
          { id: "keep-2", name: "read", args: {} },
          { id: "cmp-2", name: "context", args: {} },
        ],
        providerData: {
          kind: "openai-responses",
          items: [
            { type: "function_call", call_id: "keep-2", name: "read", arguments: "{}" },
            { type: "function_call", call_id: "cmp-2", name: "context", arguments: "{}" },
          ],
        },
      },
      { role: "tool", toolCallId: "cmp-2", name: "context", content: "ok" },
    ];
    stripCompactionToolCall(responses, "cmp-2");
    expect(responses[0]?.role === "assistant" && responses[0].providerData).toEqual({
      kind: "openai-responses",
      items: [{ type: "function_call", call_id: "keep-2", name: "read", arguments: "{}" }],
    });

    const gemini: Message[] = [
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [
          { id: "call_gemini_0_1", name: "read", args: {} },
          { id: "call_gemini_1_1", name: "context", args: {} },
        ],
        providerData: {
          kind: "gemini",
          parts: [
            { functionCall: { name: "read", args: {} } },
            { functionCall: { name: "context", args: {} } },
          ],
        },
      },
      { role: "tool", toolCallId: "call_gemini_1_1", name: "context", content: "ok" },
    ];
    stripCompactionToolCall(gemini, "call_gemini_1_1");
    expect(gemini[0]?.role === "assistant" && gemini[0].providerData).toEqual({
      kind: "gemini",
      parts: [{ functionCall: { name: "read", args: {} } }],
    });
  });

  test("Twin infer preserves provider_data across multi-turn tool calls", async () => {
    const cwd = await tempDir();
    await Bun.write(join(cwd, "info.txt"), "hello\n");
    const seenRequests: ModelRequest[] = [];
    let turn = 0;
    const blocks = [
      { type: "thinking", thinking: "plan", signature: "sig-123" },
      { type: "tool_use", id: "t1", name: "read", input: { path: "info.txt" } },
    ];
    const provider: ModelProvider = {
      id: "anthropic-stub",
      model: "claude-test",
      async *stream(request): AsyncIterable<ModelEvent> {
        seenRequests.push(structuredClone(request));
        turn += 1;
        if (turn === 1) {
          yield { type: "provider_data", data: { kind: "anthropic", blocks } };
          yield { type: "tool_call", id: "t1", name: "read", args: { path: "info.txt" } };
          yield { type: "done", reason: "tool_use" };
          return;
        }
        yield { type: "text", delta: '{"ok":true}' };
        yield { type: "done", reason: "end" };
      },
    };
    const res = await infer(
      { provider, providerId: "anthropic-stub", model: "claude-test", price: () => 0 },
      "sys",
      "check info.txt",
      new AbortController().signal,
      [],
      { workspace: twinWorkspace({ cwd, desk: join(cwd, "desk"), network: false }) },
    );
    expect(res.value).toEqual({ ok: true });
    const assistantMsg = seenRequests[1]?.messages.find((m) => m.role === "assistant");
    expect(assistantMsg?.role === "assistant" && assistantMsg.providerData).toEqual({
      kind: "anthropic",
      blocks,
    });
  });
});

describe("B7: deliverToolMedia marks appended message as synthetic", () => {
  test("appended media user message has synthetic: true and does not shift pageStartIndex", async () => {
    const messages: Message[] = [{ role: "user", content: "take screenshot" }];
    await deliverToolMedia(
      messages,
      [{ id: "c1", name: "screenshot", args: {} }],
      [
        {
          ok: true,
          output: "captured",
          attachments: [{ id: "att-1", mediaType: "image/png", bytes: 4, name: "screen.png" }],
        },
      ],
      {
        signal: new AbortController().signal,
        emit: () => undefined,
        loadMedia: async () => [{ mediaType: "image/png", data: "AAAA", name: "screen.png" }],
      } as unknown as LoopOptions,
    );
    expect(messages).toHaveLength(2);
    expect(messages[1]).toMatchObject({ role: "user", synthetic: true });
    expect(pageStartIndex(messages)).toBe(0);
  });
});

describe("B8: polling and read-only tool loop detection", () => {
  test("detects consecutive identical no-progress polling calls and resets when output changes", () => {
    const tracker = new CommandRepeatTracker();
    const poll = { id: "j", name: "jobs", args: { op: "wait", id: "job-1" } };
    const same = { ok: true, output: "still running" };
    expect(tracker.observe(poll, same)).toBeUndefined();
    expect(tracker.observe(poll, same)).toBeUndefined();
    expect(tracker.observe(poll, same)).toBeUndefined();
    const fourth = tracker.observe(poll, same);
    expect(fourth?.kind).toBe("poll_repeat");
    expect(fourth?.count).toBe(4);

    // Output changing resets the streak.
    expect(tracker.observe(poll, { ok: true, output: "progress 50%" })).toBeUndefined();
    expect(tracker.observe(poll, { ok: true, output: "progress 80%" })).toBeUndefined();

    // Bash exit 0 with identical empty output also triggers at 4.
    const bashPoll = { id: "b", name: "bash", args: { command: "cat status.txt" } };
    const emptyOk = { ok: true, output: "", data: { exitCode: 0 } };
    expect(tracker.observe(bashPoll, emptyOk)).toBeUndefined();
    expect(tracker.observe(bashPoll, emptyOk)).toBeUndefined();
    expect(tracker.observe(bashPoll, emptyOk)).toBeUndefined();
    expect(tracker.observe(bashPoll, emptyOk)?.kind).toBe("poll_repeat");
  });

  test("detects 2-step oscillating succeeding read-only cycles (read <-> grep)", () => {
    const tracker = new CommandRepeatTracker();
    const readA = { id: "r", name: "read", args: { path: "a.ts" } };
    const grepB = { id: "g", name: "grep", args: { pattern: "foo" } };
    const resA = { ok: true, output: "const foo = 1;" };
    const resB = { ok: true, output: "a.ts:1:const foo = 1;" };

    let hit: ReturnType<CommandRepeatTracker["observe"]>;
    for (let i = 0; i < 4; i += 1) {
      hit = tracker.observe(readA, resA) ?? hit;
      hit = tracker.observe(grepB, resB) ?? hit;
    }
    expect(hit?.kind).toBe("oscillating_cycle");
    expect(hit?.exitCode).toBe(0);
  });
});

describe("B9: RepetitionGuard avoids Markdown table false positives", () => {
  test("wide Markdown table divider lines and repeated cell values do not trip repetition_loop", () => {
    for (const table of [
      `|${" --- |".repeat(60)}`,
      `---${"+---".repeat(90)}`,
      `| Metric |${" Yes |".repeat(20)}`,
      `| Feature |${" TBD |".repeat(18)}`,
      `| Check |${" N/A |".repeat(18)}`,
      `| Suite |${" pass |".repeat(18)}`,
    ]) {
      expect(detectRepetitionLoop(table)).toBeUndefined();
    }
    expect(detectRepetitionLoop(`stuck ${"again ".repeat(16)}`)?.kind).toBe("substring");
  });
});

describe("B10: worker tool operation-aware field aliases", () => {
  test("maps prompt/instructions to message for steer and to task for start", () => {
    const tool = workerTool(async () => ({ ok: true }));

    const steerPrompt = repairToolInput(tool, { operation: "steer", prompt: "use darker border" });
    expect(steerPrompt.correction).toBeUndefined();
    expect(steerPrompt.input).toEqual({ operation: "steer", message: "use darker border" });

    const steerInstr = repairToolInput(tool, { op: "steer", instructions: "keep it short" });
    expect(steerInstr.correction).toBeUndefined();
    expect(steerInstr.input).toEqual({ operation: "steer", message: "keep it short" });

    const startPrompt = repairToolInput(tool, { operation: "start", prompt: "build dashboard" });
    expect(startPrompt.correction).toBeUndefined();
    expect(startPrompt.input).toEqual({ operation: "start", task: "build dashboard" });

    const startInstr = repairToolInput(tool, { operation: "start", instructions: "ship API" });
    expect(startInstr.correction).toBeUndefined();
    expect(startInstr.input).toEqual({ operation: "start", task: "ship API" });
  });
});
