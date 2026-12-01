import { expect, test } from "bun:test";
import { SessionStateSchema } from "../../shared/session-state";
import { WorkerReferences } from "../../src/app/worker-references";
import type { Event } from "../../src/core/types";
import { t } from "../../ui/src/lib/i18n.svelte";
import { toolReferences } from "../../ui/src/lib/markdown/tool-references";
import { type SessionEvent, TaskView } from "../../ui/src/lib/run/view.svelte";
import {
  conversationItems,
  conversationLiveState,
  reasoningPreviewLine,
  workerMirrors,
} from "../../ui/src/lib/run/worker-mirrors";
import { searchThread } from "../../ui/src/lib/ui-polish";

const call = { id: "provider-id", name: "bash", args: { command: "bun test" } };
const parent = "parent";
const child = "child";
const wrap = (event: Exclude<Event, { type: "worker.event" }>) => ({
  type: "worker.event" as const,
  sessionId: parent,
  event,
});

test("Worker keeps the composer busy and exposes graceful stop while Talker is idle", () => {
  const view = new TaskView({ checkpointSaved() {} });
  const state = SessionStateSchema.parse({
    sessionId: parent,
    epoch: "talker",
    revision: 1,
    phase: "idle",
    running: false,
    interrupted: false,
    turns: 1,
    queue: [],
    approvals: [],
    jobs: [],
  });
  view.applyState(state);
  view.apply(
    wrap({
      type: "session.started",
      sessionId: child,
      provider: "test",
      model: "test",
      prompt: "Verify project",
    }),
  );
  expect(view.phase).toBe("idle");
  expect(view.busy).toBe(true);
  expect(view.stopping).toBe(false);
  const stopped = wrap({
    type: "session.state",
    sessionId: child,
    state: {
      ...state,
      sessionId: child,
      epoch: "worker",
      phase: "running",
      running: true,
      stopRequested: true,
    },
  });
  view.apply(stopped);
  expect(view.stopping).toBe(true);
  view.applyState({ ...state, revision: 2 });
  expect(view.stopping).toBe(true);
  const restored = new TaskView({ checkpointSaved() {} });
  restored.restore([stopped]);
  expect(restored.busy).toBe(true);
  expect(restored.stopping).toBe(true);
  view.coreLost();
  expect(view.busy).toBe(false);
  expect(view.stopping).toBe(false);
});

test("reference parser resolves known prose references and preserves code, links, escapes and unknown IDs", () => {
  const known = new Set(["w_id"]);
  const source =
    "Проверяем:\n\n[[w_id]]\n\n`[[w_id]]`\n\n```text\n[[w_id]]\n```\n\n[link](https://example.test/[[w_id]])\n\n[[unknown]]";
  expect(toolReferences(source, known).filter((part) => part.kind === "tool")).toEqual([
    { kind: "tool", id: "w_id" },
  ]);
  expect(toolReferences("\\[\\[w_id]]", known)).toEqual([
    { kind: "markdown", text: "\\[\\[w_id]]" },
  ]);
});

test("live and replayed projection share one canonical RunAction inside unified RunGroup", () => {
  const view = new TaskView({ checkpointSaved() {} });
  const started = wrap({ type: "tool.started", sessionId: child, call });
  view.apply(started);
  const run = view.thread.items.find((entry) => entry.kind === "run");
  if (run?.kind !== "run") throw new Error("missing unified run");
  const action = run.summary.list[0];
  view.apply(
    wrap({ type: "tool.output", sessionId: child, callId: call.id, text: "live output\n" }),
  );
  expect(action?.detail?.output).toBe("live output\n");
  expect(workerMirrors(view.thread.items).get(call.id)).toBe(action);
  const finished = wrap({
    type: "tool.finished",
    sessionId: child,
    call,
    result: { ok: true, output: "finished", durationMs: 20 },
  });
  view.apply(finished);
  const completed = run.summary.list[0];
  expect(completed?.id).toBe(action?.id);
  expect(completed?.detail?.output).toBe("finished");
  expect(completed?.running ?? false).toBe(false);
  const restored = new TaskView({ checkpointSaved() {} });
  restored.restore([started, finished]);
  const restoredRun = restored.thread.items.find((entry) => entry.kind === "run");
  expect(restoredRun?.kind === "run" ? restoredRun.summary.list : []).toMatchObject([
    { id: call.id, detail: { output: "finished" } },
  ]);
});

test("provider reuse gets a new scoped reference, while live and durable events use the same reference", () => {
  const ids = new WorkerReferences();
  const input: Event = {
    type: "message.finished",
    sessionId: child,
    text: "",
    reasoning: "",
    toolCalls: [call],
  };
  const message = ids.event(input);
  const first = ids.event({ type: "tool.started", sessionId: child, call });
  if (message.type !== "message.finished" || first.type !== "tool.started")
    throw new Error("wrong event");
  const messageCall = message.toolCalls[0];
  if (!messageCall) throw new Error("missing tool call");
  expect(first.call.id).toBe(messageCall.id);
  expect(ids.event(input)).toBe(message);
  const second = ids.event({ ...input });
  if (second.type !== "message.finished") throw new Error("wrong event");
  expect(second.toolCalls[0]?.id).not.toBe(first.call.id);
});

test("a Talker state snapshot does not resolve a pending Worker approval", () => {
  const view = new TaskView({ checkpointSaved() {} });
  view.apply(
    wrap({
      type: "approval.requested",
      sessionId: child,
      approval: {
        id: "approval-worker",
        action: "shell",
        tool: "bash",
        target: "bun test",
        reason: "permission required",
        createdAt: 1,
        expiresAt: 10000,
      },
    }),
  );
  view.applyState({
    sessionId: parent,
    epoch: "talker",
    revision: 1,
    phase: "idle",
    running: false,
    interrupted: false,
    turns: 0,
    queue: [],
    approvals: [],
    jobs: [],
  });
  expect(view.thread.items.find((item) => item.kind === "approval")).toMatchObject({
    state: "pending",
    owner: "worker",
    sessionId: parent,
  });
});

test("Talker messages keep their text and chronological position between unified RunGroup segments, live and after replay", () => {
  const events: SessionEvent[] = [
    { type: "turn.started", sessionId: parent, turn: 1 },
    { type: "message.delta", sessionId: parent, text: "Сначала проверю документацию." },
    {
      type: "message.finished",
      sessionId: parent,
      text: "Сначала проверю документацию.",
      reasoning: "",
      toolCalls: [],
    },
    wrap({ type: "tool.started", sessionId: child, call }),
    wrap({ type: "tool.finished", sessionId: child, call, result: { ok: true, output: "read" } }),
    { type: "turn.started", sessionId: parent, turn: 2 },
    { type: "message.delta", sessionId: parent, text: "Теперь сверяю реализацию." },
    {
      type: "message.finished",
      sessionId: parent,
      text: "Теперь сверяю реализацию.",
      reasoning: "",
      toolCalls: [],
    },
    wrap({ type: "tool.started", sessionId: child, call: { ...call, id: "second" } }),
    { type: "turn.started", sessionId: parent, turn: 3 },
    { type: "message.started", sessionId: parent },
    { type: "message.delta", sessionId: parent, text: "Черновик текущего ответа" },
    { type: "message.reset", sessionId: parent, reason: "retry" },
    { type: "message.delta", sessionId: parent, text: "Нашёл расхождение." },
    {
      type: "message.finished",
      sessionId: parent,
      text: "Нашёл расхождение.",
      reasoning: "",
      toolCalls: [],
    },
    wrap({ type: "tool.started", sessionId: child, call: { ...call, id: "third" } }),
  ];
  const live = new TaskView({ checkpointSaved() {} });
  for (const event of events) live.apply(event);
  const restored = new TaskView({ checkpointSaved() {} });
  restored.restore(
    events.filter((event) => event.type !== "message.delta" && event.type !== "message.reset"),
  );
  for (const view of [live, restored]) {
    const timeline = conversationItems(view.thread.items);
    expect(
      timeline
        .filter((item) => item.kind === "answer" || item.kind === "run")
        .map((item) =>
          item.kind === "answer"
            ? item.text
            : item.kind === "run"
              ? item.summary.list.map((action) => action.id).join(",")
              : "",
        ),
    ).toEqual([
      "Сначала проверю документацию.",
      call.id,
      "Теперь сверяю реализацию.",
      "second",
      "Нашёл расхождение.",
      "third",
    ]);
    expect(timeline.filter((item) => item.kind === "answer").every((item) => !item.streaming)).toBe(
      true,
    );
  }
});

test("Worker reasoning projects into unified RunGroup chronologically before tool calls and survives replay", () => {
  const start = Date.parse("2026-11-22T11:05:00.000Z");
  const events: SessionEvent[] = [
    {
      type: "session.started",
      sessionId: parent,
      provider: "test",
      model: "test",
      role: "talker",
      prompt: "Draw a pelican",
      timestamp: start,
    },
    {
      ...wrap({
        type: "session.started",
        sessionId: child,
        provider: "test",
        model: "test",
        prompt: "Draw",
      }),
      timestamp: start + 300,
    },
    {
      type: "session.finished",
      sessionId: parent,
      result: {
        sessionId: parent,
        pass: false,
        stopReason: "end",
        summary: "",
        turns: 1,
        usage: { input: 1, output: 1, cached: 0 },
      },
      timestamp: start + 400,
    },
    { ...wrap({ type: "turn.started", sessionId: child, turn: 1 }), timestamp: start + 450 },
    {
      ...wrap({
        type: "reasoning.delta",
        sessionId: child,
        text: "Line 1\nPlanning wheel geometry",
      }),
      timestamp: start + 500,
    },
  ];
  const view = new TaskView({ checkpointSaved() {} });
  for (const event of events) view.apply(event);

  const run = conversationItems(view.thread.items).find((item) => item.kind === "run");
  if (run?.kind !== "run") throw new Error("missing unified run");
  expect(run.summary.live).toBe(true);
  expect(run.summary.turns[0]).toMatchObject({
    reasoning: "Line 1\nPlanning wheel geometry",
    reasoningStreaming: true,
    reasoningStartedAt: start + 500,
  });
  expect(reasoningPreviewLine(run.summary.turns[0]?.reasoning ?? "")).toBe(
    "Planning wheel geometry",
  );
  expect(searchThread(conversationItems(view.thread.items), "wheel geometry")).toHaveLength(1);

  const liveState = conversationLiveState(view);
  expect(liveState.live).toBe(true);
  expect(liveState.liveLabel).toBe(t("Thinking"));

  view.apply({
    ...wrap({
      type: "tool_call.progress",
      sessionId: child,
      index: 0,
      name: "write",
      delta: '{"path":"a.svg"}',
    }),
    timestamp: start + 5500,
  });
  expect(run.summary.turns[0]?.reasoningStreaming).toBe(false);
  expect(run.summary.turns[0]?.reasoningMs).toBe(5000);
  expect(conversationLiveState(view).pendingCalls).toHaveLength(1);

  const finishWorker: SessionEvent = {
    ...wrap({
      type: "message.finished",
      sessionId: child,
      text: "",
      reasoning: "Line 1\nPlanning wheel geometry",
      toolCalls: [call],
    }),
    timestamp: start + 6500,
    reasoningStartedAt: start + 500,
  };
  const startTool: SessionEvent = {
    ...wrap({ type: "tool.started", sessionId: child, call }),
    timestamp: start + 6600,
  };
  view.apply(finishWorker);
  view.apply(startTool);
  expect(run.summary.turns[0]?.reasoningMs).toBe(6000);
  expect(run.summary.list.map((action) => action.id)).toEqual([call.id]);

  const restored = new TaskView({ checkpointSaved() {} });
  restored.restore([
    ...events.filter(
      (event) => !(event.type === "worker.event" && event.event.type === "reasoning.delta"),
    ),
    finishWorker,
    startTool,
  ]);
  const restoredRun = conversationItems(restored.thread.items).find((item) => item.kind === "run");
  expect(restoredRun?.kind === "run" ? restoredRun.summary.turns[0] : undefined).toMatchObject({
    reasoning: "Line 1\nPlanning wheel geometry",
    reasoningStreaming: false,
    reasoningMs: 6000,
  });
  expect(restoredRun?.kind === "run" ? restoredRun.summary.list.map((a) => a.id) : []).toEqual([
    call.id,
  ]);
});
