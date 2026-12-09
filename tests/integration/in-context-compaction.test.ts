import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runLoop } from "../../src/core/loop/loop";
import type { LoopEvent, LoopOptions } from "../../src/core/loop/types";
import { PageWriter } from "../../src/core/pages/writer";
import type { Message } from "../../src/core/types";
import type { ModelEvent, ModelProvider, ModelRequest } from "../../src/providers/types";
import { pageSink } from "../../src/store/pages";
import { sessionPaths } from "../../src/store/paths";
import { builtinTools } from "../../src/tools/builtin";
import { contextTool } from "../../src/tools/context/run";
import { ToolRegistry } from "../../src/tools/registry";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const directories: string[] = [];
afterEach(async () => {
  await Promise.all(
    directories.splice(0).map((path) => rm(path, { recursive: true, force: true })),
  );
});

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

const fallbackFields = {
  progress: "Completed one logical block",
  locations: "note.txt",
  instructions: "Write note.txt and compact",
  nextSteps: "Finish cleanly",
  risks: "none",
};

const end = (text: string): ModelEvent[] => [
  { type: "text", delta: text },
  { type: "done", reason: "end" },
];

const call = (id: string, name: string, args: unknown): ModelEvent[] => [
  { type: "tool_call", id, name, args },
  { type: "done", reason: "tool_use" },
];

async function makeOptions(provider: ModelProvider, emit: (event: LoopEvent) => void) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-in-context-compact-"));
  directories.push(cwd);
  const paths = sessionPaths(cwd, "s_compact");
  const tools = new ToolRegistry([...builtinTools(), contextTool], { limits });
  const options: LoopOptions = {
    role: "worker",
    provider,
    tools,
    system: "Worker page test",
    maxTurns: 20,
    maxTokens: 2000,
    contextWindow: 100_000,
    reserveTokens: 2000,
    continuations: 0,
    parallelTools: true,
    signal: new AbortController().signal,
    emit,
    toolContext: {
      cwd,
      logDir: paths.logs,
      sessionId: "s_compact",
      limits,
      reads: new ReadTracker(),
    },
    pageWriter: new PageWriter({
      provider,
      maxOutputTokens: 2000,
      contextWindow: 100_000,
      sink: pageSink(paths),
    }),
  };
  return options;
}

test("tool-triggered compact strips the tool call from model view, injects summary instructions on warm context, and archives page", async () => {
  const detail = "WARM_CACHE_DETAIL_77412";
  const inContextSummary = {
    progress: "Created auth.txt with the requested token and verified write succeeded.",
    locations: "auth.txt",
    instructions: "Preserve the auth token format and build the follow-up step.",
    nextSteps: "Continue to the next stage after compaction.",
    risks: "none",
  };
  const requests: ModelRequest[] = [];
  let step = 0;
  const provider: ModelProvider = {
    id: "in-context-compact",
    model: "in-context-compact",
    async *stream(request) {
      requests.push(structuredClone(request));
      if (request.toolChoice === "none") {
        yield { type: "usage", input: 500, output: 120, cached: 450 };
        for (const event of end(JSON.stringify(inContextSummary))) yield event;
        return;
      }
      step += 1;
      if (step === 1) {
        for (const event of call("w1", "write", { path: "auth.txt", content: detail })) yield event;
        return;
      }
      if (step === 2) {
        for (const event of call("cmp-1", "context", {
          op: "compact",
          focus: "Preserve auth token format",
        }))
          yield event;
        return;
      }
      if (step === 3) {
        for (const event of call("s1", "context", { op: "search", query: detail })) yield event;
        return;
      }
      for (const event of end("<summary>All done after warm compaction.</summary>")) yield event;
    },
  };
  const events: LoopEvent[] = [];
  const messages: Message[] = [];
  const options = await makeOptions(provider, (event) => events.push(event));
  const result = await runLoop("Create auth.txt and then continue.", { ...options, messages });

  expect(result.stopReason).toBe("done");
  expect(requests).toHaveLength(5);

  const summaryReq = requests[2];
  expect(summaryReq?.toolChoice).toBe("none");
  expect(summaryReq?.system).toBe(requests[1]?.system);
  expect(summaryReq?.tools).toEqual(requests[1]?.tools);
  expect(
    summaryReq?.messages.some(
      (msg) =>
        (msg.role === "assistant" && msg.toolCalls.some((c) => c.id === "cmp-1")) ||
        (msg.role === "tool" && msg.toolCallId === "cmp-1"),
    ),
  ).toBe(false);
  expect(
    summaryReq?.messages.some(
      (msg) => msg.role === "assistant" && msg.toolCalls.some((c) => c.id === "w1"),
    ),
  ).toBe(true);

  const injected = summaryReq?.messages.at(-1);
  expect(injected?.role).toBe("user");
  expect(injected?.content).toContain("CRITICAL: Respond with JSON text only.");
  expect(injected?.content).toContain("Response schema");
  expect(injected?.content).toContain("Focus the summary on: Preserve auth token format");

  const afterCompactReq = requests[3];
  expect(afterCompactReq?.messages).toHaveLength(1);
  expect(afterCompactReq?.messages[0]?.content).toContain(inContextSummary.progress);
  expect(afterCompactReq?.messages[0]?.content).toContain(
    "Resume directly from the next step without mentioning compaction",
  );
  expect(afterCompactReq?.messages[0]?.content).not.toContain(detail);

  const compactedEvent = events.find((event) => event.type === "context.compacted");
  expect(compactedEvent?.type).toBe("context.compacted");
  if (compactedEvent?.type === "context.compacted") {
    expect(compactedEvent.source).toBe("model");
    expect(compactedEvent.page).toBe(1);
    expect(compactedEvent.kept).toBe(0);
  }
  const searchFinished = events.find(
    (event) => event.type === "tool.finished" && event.call.id === "s1",
  );
  expect(searchFinished?.type === "tool.finished" && searchFinished.result.output).toContain(
    detail,
  );
});

test("tool-triggered compact falls back directly to deterministic summary without a cold LLM call when in-context summary fails", async () => {
  let step = 0;
  let coldCalls = 0;
  const provider: ModelProvider = {
    id: "in-context-fallback",
    model: "in-context-fallback",
    async *stream(request) {
      if (request.toolChoice === "none") {
        for (const event of end("not valid json at all")) yield event;
        return;
      }
      if (request.tools.length === 0) {
        coldCalls += 1;
        for (const event of end(JSON.stringify(fallbackFields))) yield event;
        return;
      }
      step += 1;
      if (step === 1) {
        for (const event of call("w1", "write", { path: "note.txt", content: "hello" }))
          yield event;
        return;
      }
      if (step === 2) {
        for (const event of call("cmp-bad", "context", { op: "compact" })) yield event;
        return;
      }
      for (const event of end("<summary>Recovered cleanly.</summary>")) yield event;
    },
  };
  const events: LoopEvent[] = [];
  const options = await makeOptions(provider, (event) => events.push(event));
  const result = await runLoop("Write note.txt and compact", options);

  expect(result.stopReason).toBe("done");
  expect(coldCalls).toBe(0);
  expect(events.some((event) => event.type === "context.summary.failed")).toBe(true);
  expect(events.find((event) => event.type === "context.compacted")).toMatchObject({
    source: "deterministic",
  });
});
