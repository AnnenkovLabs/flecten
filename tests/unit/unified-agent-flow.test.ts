import { expect, test } from "bun:test";
import { compactConversation } from "../../src/app/conversation-helpers";
import { createCompactionState } from "../../src/context";
import { compactContextIfNeeded } from "../../src/core/loop/context";
import type { SessionHandle } from "../../src/core/session/session";
import type { Event, Message } from "../../src/core/types";
import { ToolRegistry } from "../../src/tools/registry";
import {
  conversationUsage,
  emptyTokenUsage,
  tokenUsageEvent,
} from "../../ui/src/lib/run/token-usage";
import { type SessionEvent, TaskView } from "../../ui/src/lib/run/view.svelte";
import { conversationItems, workerMirrors } from "../../ui/src/lib/run/worker-mirrors";

const call = { id: "provider-id", name: "bash", args: { command: "bun test" } };
const parent = "parent";
const child = "child";
const wrap = (event: Exclude<Event, { type: "worker.event" }>) => ({
  type: "worker.event" as const,
  sessionId: parent,
  event,
});

test("internal coordination tools stay hidden while real Worker calls project cleanly into RunGroup", () => {
  const view = new TaskView({ checkpointSaved() {} });
  const internalStart = {
    id: "start-worker",
    name: "worker",
    args: { operation: "start", task: "Inspect README" },
  };
  const internalContext = {
    id: "ctx-begin",
    name: "context",
    args: { op: "begin", title: "Check", objective: "Inspect" },
  };
  const internalAsk = { id: "ask-t", name: "ask_talker", args: { peek: true } };
  const internalCriterion = { id: "crit", name: "criterion", args: { operation: "list" } };
  const realCalls = [call, { ...call, id: "fast", name: "read", args: { path: "README.md" } }];
  const events: SessionEvent[] = [
    {
      type: "session.started",
      sessionId: parent,
      provider: "test",
      model: "test",
      role: "talker",
      prompt: "Check project",
    },
    {
      type: "tool_call.progress",
      sessionId: parent,
      index: 0,
      name: "worker",
      delta: '{"op":"start"}',
    },
    {
      type: "message.finished",
      sessionId: parent,
      text: "",
      reasoning: "",
      toolCalls: [internalStart],
    },
    { type: "tool.started", sessionId: parent, call: internalStart },
    {
      type: "tool.finished",
      sessionId: parent,
      call: internalStart,
      result: { ok: true, output: "{}" },
    },
    wrap({
      type: "session.started",
      sessionId: child,
      provider: "test",
      model: "test",
      prompt: "Inspect",
    }),
    wrap({
      type: "tool_call.progress",
      sessionId: child,
      index: 0,
      name: "ask_talker",
      delta: "{}",
    }),
    wrap({ type: "tool.started", sessionId: child, call: internalContext }),
    wrap({
      type: "tool.finished",
      sessionId: child,
      call: internalContext,
      result: { ok: true, output: "ok" },
    }),
    wrap({ type: "tool.started", sessionId: child, call: internalAsk }),
    wrap({
      type: "tool.finished",
      sessionId: child,
      call: internalAsk,
      result: { ok: true, output: "ok" },
    }),
    wrap({ type: "tool.started", sessionId: child, call: internalCriterion }),
    wrap({
      type: "tool.finished",
      sessionId: child,
      call: internalCriterion,
      result: { ok: true, output: "ok" },
    }),
    ...realCalls.flatMap((entry) => [
      wrap({ type: "tool.started", sessionId: child, call: entry }),
      wrap({
        type: "tool.finished",
        sessionId: child,
        call: entry,
        result: { ok: true, output: entry.id },
      }),
    ]),
  ];
  for (const event of events) view.apply(event);
  expect(view.thread.pendingCalls).toHaveLength(0);
  expect(view.worker.pendingCalls).toHaveLength(0);
  const runs = conversationItems(view.thread.items).filter((item) => item.kind === "run");
  expect(runs).toHaveLength(1);
  expect(runs[0]?.summary.list.map((action) => action.id)).toEqual(
    realCalls.map((entry) => entry.id),
  );
  expect(view.worker.items[0]?.actions.map((action) => action.id)).toEqual(
    realCalls.map((entry) => entry.id),
  );
  const restored = new TaskView({ checkpointSaved() {} });
  restored.restore(events);
  const restoredRuns = conversationItems(restored.thread.items).filter(
    (item) => item.kind === "run",
  );
  expect(restoredRuns).toHaveLength(1);
  expect(restoredRuns[0]?.summary.list.map((action) => action.id)).toEqual(
    realCalls.map((entry) => entry.id),
  );
  expect(workerMirrors(view.thread.items).get(call.id)).toBe(view.worker.items[0]?.actions[0]);
});

test("same-model Talker and Worker usage merges cleanly while distinct role models stay itemized", () => {
  const talker = tokenUsageEvent(
    tokenUsageEvent(emptyTokenUsage(), {
      type: "session.started",
      sessionId: parent,
      provider: "p1",
      model: "m1",
      prompt: "hi",
    }),
    {
      type: "usage",
      sessionId: parent,
      provider: "p1",
      model: "m1",
      usage: { input: 10, output: 5, cached: 0 },
    },
  );
  const sameWorker = tokenUsageEvent(
    tokenUsageEvent(emptyTokenUsage(), {
      type: "session.started",
      sessionId: child,
      provider: "p1",
      model: "m1",
      prompt: "hi",
    }),
    {
      type: "usage",
      sessionId: child,
      provider: "p1",
      model: "m1",
      usage: { input: 100, output: 50, cached: 0 },
    },
  );
  const merged = conversationUsage(talker, sameWorker);
  expect(merged.models).toHaveLength(1);
  expect(merged.models[0]).toMatchObject({ provider: "p1", model: "m1", input: 110, output: 55 });
  expect(merged.models[0]?.role).toBeUndefined();

  const distinctWorker = tokenUsageEvent(
    tokenUsageEvent(emptyTokenUsage(), {
      type: "session.started",
      sessionId: child,
      provider: "p1",
      model: "m2",
      prompt: "hi",
    }),
    {
      type: "usage",
      sessionId: child,
      provider: "p1",
      model: "m2",
      usage: { input: 100, output: 50, cached: 0 },
    },
  );
  const split = conversationUsage(talker, distinctWorker);
  expect(split.models).toHaveLength(2);
  expect(split.models.map((entry) => `${entry.role}:${entry.model}`)).toEqual([
    "Talker:m1",
    "Worker:m2",
  ]);
});

test("unified context meter avoids bouncing down to Talker's tiny usage while Worker holds real context", () => {
  const view = new TaskView({ checkpointSaved() {} });
  view.apply({
    type: "session.started",
    sessionId: parent,
    provider: "p1",
    model: "m1",
    role: "talker",
    prompt: "Check project",
  });
  view.apply({
    type: "context.usage",
    sessionId: parent,
    used: 4_000,
    window: 100_000,
    reserve: 0,
    source: "provider",
  });
  view.apply(
    wrap({
      type: "context.usage",
      sessionId: child,
      used: 45_000,
      window: 100_000,
      reserve: 0,
      source: "provider",
    }),
  );
  expect(view.contextView(100_000).percent).toBe(45);
  // Talker waking up with either small or larger dialogue usage must not override Worker's meter.
  view.apply({
    type: "context.usage",
    sessionId: parent,
    used: 82_000,
    window: 100_000,
    reserve: 0,
    source: "provider",
  });
  expect(view.contextView(100_000).percent).toBe(45);
});

test("manual conversation compaction targets only Worker and never compacts Talker", async () => {
  const sent: string[] = [];
  const worker = {
    send: async (command: { type: string }) => {
      sent.push(`worker:${command.type}`);
      return { compacted: true };
    },
  } as unknown as SessionHandle;
  const reply = await compactConversation(worker, { type: "context.compact", focus: "tests" });
  expect(sent).toEqual(["worker:context.compact"]);
  expect(reply.compacted).toBe(true);
});

test("Talker loop compacts its own history when over working-set limit or requested", async () => {
  const history: Message[] = [
    { role: "user", content: "Original user requirement ".repeat(80) },
    { role: "assistant", content: "Acknowledged ".repeat(80), reasoning: "", toolCalls: [] },
    { role: "user", content: "Follow-up clarification ".repeat(80) },
  ];
  const snapshot = history.map((entry) => ({ ...entry }));
  const events: string[] = [];
  const outcome = await compactContextIfNeeded(history, {
    role: "talker",
    system: "Talker system prompt",
    tools: new ToolRegistry([], {
      limits: {
        maxOutputBytes: 50_000,
        maxOutputLines: 2_000,
        bashTimeoutMs: 10_000,
        readLimitLines: 2_000,
      },
    }),
    contextWindow: 10_000,
    workingSetTokens: 1_200,
    reserveTokens: 200,
    compactionState: createCompactionState(),
    takeCompactionRequest: () => ({ focus: "everything" }),
    signal: new AbortController().signal,
    emit: (event) => events.push(event.type),
    toolContext: { logDir: "/tmp/flecten-test-logs" },
  });
  expect(outcome.compacted).toBe(true);
  expect(history.length).toBeLessThan(snapshot.length);
  expect(events).toContain("context.compacted");
  expect(events).toContain("context.usage");
});
