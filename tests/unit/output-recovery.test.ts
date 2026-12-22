import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { defaultConfig } from "../../src/config/defaults";
import { RetryPolicy } from "../../src/core/goal/retry";
import { runLoop } from "../../src/core/loop/loop";
import type { LoopEvent, LoopOptions } from "../../src/core/loop/types";
import { PageRuntime } from "../../src/core/pages/runtime";
import { StreamError } from "../../src/providers/sse";
import type { ModelEvent, ModelProvider } from "../../src/providers/types";
import { contextTool } from "../../src/tools/context/run";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { scriptedProvider } from "../helpers/fake-provider";
import { untimed } from "../helpers/message-time";

const dirs: string[] = [];
afterEach(async () => {
  for (const dir of dirs.splice(0)) await rm(dir, { recursive: true, force: true });
});

const call = (id: string, args: object = {}, name = "record"): ModelEvent => ({
  type: "tool_call",
  id,
  name,
  args,
});
const batch = (...calls: ModelEvent[]): ModelEvent[] => [
  ...calls,
  { type: "done", reason: "tool_use" },
];
const done: ModelEvent[] = [
  { type: "text", delta: "finished" },
  { type: "done", reason: "end" },
];
const failed = (id: string) => batch(call(id));
const draft: ModelEvent = { type: "text", delta: "incomplete" };
const receipt: ModelEvent = { type: "usage", input: 7, output: 2, cached: 0 };

async function fixture(scripts: ModelEvent[][]) {
  const cwd = await mkdtemp(join(tmpdir(), "output-recovery-"));
  dirs.push(cwd);
  const limits = defaultConfig().tools;
  const provider = scriptedProvider(scripts);
  const events: LoopEvent[] = [];
  const writes: string[] = [];
  const tools = new ToolRegistry(
    [
      contextTool,
      defineTool({
        name: "record",
        description: "record",
        mutating: true,
        schema: z.object({ value: z.string() }),
        async execute({ value }) {
          writes.push(value);
          if (value === "uncertain")
            return {
              ok: false,
              output: "",
              error: "Uncertain",
              data: { errorKind: "invalid_args" },
            };
          return { ok: true, output: "confirmed" };
        },
      }),
    ],
    { limits },
  );
  const options: LoopOptions = {
    provider,
    tools,
    system: "test",
    responseFormat: "plain",
    signal: new AbortController().signal,
    emit: (e) => events.push(e),
    maxTurns: 8,
    maxTokens: 1000,
    contextWindow: 100_000,
    reserveTokens: 1000,
    retryPolicy: new RetryPolicy({ baseDelayMs: 0 }),
    continuations: 0,
    parallelTools: true,
    toolContext: {
      sessionId: "s",
      cwd,
      logDir: join(cwd, "logs"),
      limits,
      reads: new ReadTracker(),
    },
  };
  return { provider, events, writes, options, run: () => runLoop("original request", options) };
}

test("rewinds exactly two rejected batches for one request and preserves the durable transcript", async () => {
  const f = await fixture([
    batch(call("committed", { value: "once" })),
    failed("bad1"),
    batch(call("bad2"), call("bad3", {}, "absent")),
    batch(call("fixed", { value: "new" })),
    done,
  ]);
  const result = await f.run();
  expect(result.stopReason).toBe("end");
  expect(f.writes).toEqual(["once", "new"]);
  const requests = f.provider.requests;
  expect(requests[2]?.messages.some((m) => m.role === "tool" && m.toolCallId === "bad1")).toBe(
    true,
  );
  expect(requests[3]?.parallelToolCalls).toBe(false);
  expect(requests[3]?.messages.map((m) => m.role)).toEqual(["user", "assistant", "tool", "user"]);
  expect(requests[3]?.messages[2]).toMatchObject({ toolCallId: "committed", content: "confirmed" });
  expect(requests[4]?.parallelToolCalls).toBe(true);
  expect(result.messages.filter((m) => m.role === "tool").map((m) => m.toolCallId)).toEqual([
    "committed",
    "bad1",
    "bad2",
    "bad3",
    "fixed",
  ]);
  expect(result.messages.filter((m) => m.role === "user")).toEqual([
    { role: "user", content: "original request", effort: "auto" },
  ]);
});

test("one rejection can be omitted after two broken responses, with all usage retained", async () => {
  const f = await fixture([
    failed("bad"),
    [draft, receipt],
    [receipt, ...batch()],
    [receipt, ...done],
  ]);
  const result = await f.run();
  expect(result.usage).toEqual({ input: 21, output: 6, cached: 0 });
  expect(f.provider.requests.at(-1)?.messages.map((m) => m.role)).toEqual(["user", "user"]);
  expect(f.events.filter((e) => e.type === "provider.retry").map((e) => e.reason)).toEqual([
    "missing_terminal",
    "missing_tool_call",
  ]);
});

test("duplicate call IDs cannot commit either mutation", async () => {
  const f = await fixture([
    batch(call("dup", { value: "one" }), call("dup", { value: "two" })),
    done,
  ]);
  expect((await f.run()).summary).toBe("finished");
  expect(f.writes).toEqual([]);
  expect(f.events.find((e) => e.type === "provider.retry")).toMatchObject({
    reason: "duplicate_tool_call_id",
  });
});

test("mixed batches and tool-supplied errors cannot authorize a rewind", async () => {
  const f = await fixture([
    batch(call("ok", { value: "one" }), call("bad")),
    batch(call("ran", { value: "uncertain" })),
    failed("bad2"),
    done,
  ]);
  await f.run();
  expect(f.writes).toEqual(["one", "uncertain"]);
  expect(
    f.provider.requests[3]?.messages.filter((m) => m.role === "tool").map((m) => m.toolCallId),
  ).toEqual(["ok", "bad", "ran", "bad2"]);
});

test("steering breaks the rejected suffix", async () => {
  const f = await fixture([failed("bad"), failed("bad2"), done]);
  let count = 0;
  f.options.takeSteering = async () => (++count === 2 ? [{ text: "New instruction" }] : []);
  await f.run();
  const request = f.provider.requests[2];
  expect(untimed(request?.messages).some((m) => m.content === "New instruction")).toBe(true);
  expect(request?.messages.filter((m) => m.role === "tool")).toHaveLength(2);
});

test("repaired page arguments survive the next turn and replay", async () => {
  const page = { title: "Inspect", objective: "Check files" };
  const f = await fixture([batch(call("begin", { operation: "begin", ...page }, "context")), done]);
  f.options.role = "worker";
  const result = await f.run();
  expect(new PageRuntime(structuredClone(result.messages)).active()).toEqual(page);
  expect(f.provider.requests[1]?.messages.find((m) => m.role === "assistant")).toMatchObject({
    toolCalls: [{ id: "begin", name: "context", args: { op: "begin", ...page } }],
  });
});

test("the page guard counts invalid context inputs toward the correction limit", async () => {
  const f = await fixture(["a", "b", "c"].map((id) => batch(call(id, { op: "begin" }, "context"))));
  f.options.role = "worker";
  await expect(f.run()).rejects.toThrow("three consecutive steps");
  expect(f.provider.requests).toHaveLength(3);
  expect(f.provider.requests[1]?.messages.find((m) => m.role === "tool")?.content).toContain(
    "objective",
  );
});

test("persistent invalid input stops even when turns are unlimited", async () => {
  const f = await fixture([failed("1"), failed("2"), failed("3")]);
  f.options.maxTurns = 0;
  await expect(f.run()).rejects.toThrow("three consecutive steps");
  expect(f.provider.requests).toHaveLength(3);
  expect(f.writes).toEqual([]);
});

test("transport recovery keeps the correction and cannot reset its limit", async () => {
  const f = await fixture([[draft], [draft], [draft]]);
  const source = f.provider;
  let count = 0;
  const provider: ModelProvider = {
    ...source,
    async *stream(request, signal) {
      if (++count === 2) throw new StreamError("disconnected", "network");
      yield* source.stream(request, signal);
    },
  };
  f.options.provider = provider;
  await expect(f.run()).rejects.toThrow("missing_terminal");
  expect(count).toBe(4);
  expect(source.requests[1]?.messages.at(-1)).toMatchObject({ ephemeral: true });
  expect(source.requests[2]?.parallelToolCalls).toBe(false);
});

test("graceful stop while scheduling repair prevents a new request", async () => {
  const f = await fixture([[draft], done]);
  const stop = new AbortController();
  f.options.stopSignal = stop.signal;
  f.options.emit = (e) => {
    if (e.type === "provider.retry") stop.abort();
  };
  await expect(f.run()).rejects.toThrow();
  expect(f.provider.requests).toHaveLength(1);
});
