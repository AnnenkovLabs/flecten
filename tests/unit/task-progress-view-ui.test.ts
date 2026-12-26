import { expect, test } from "bun:test";
import type { TaskProgress } from "../../shared/task-progress";
import { attachedEvents } from "../../ui/src/lib/run/attach";
import {
  progressCount,
  progressLabel,
  progressTime,
  remainingTime,
} from "../../ui/src/lib/run/progress-labels";
import { type SessionEvent, TaskView } from "../../ui/src/lib/run/view.svelte";
import { Journal } from "../helpers/journal";

const running: TaskProgress = {
  taskId: "reading",
  revision: 1,
  status: "running",
  phase: "working",
  basis: "activity",
  rounds: 1,
  check: "absent",
  reviewed: false,
  at: 1000,
  startedAt: 1000,
  activeMs: 0,
  value: 0.1,
  confirmed: 0,
  drift: { ceiling: 0.2, tauMs: 1000 },
};
const snapshot = (progress: TaskProgress): SessionEvent => ({
  type: "task.progress",
  sessionId: "chat",
  progress,
});
const { drift: _drift, ...base } = running;
const stopped: TaskProgress = { ...base, revision: 2, status: "stopped" };

test("a late pause freezes the displayed floor, with no phantom progress on older revisions", () => {
  const view = new TaskView({ checkpointSaved() {} });
  view.apply(snapshot(running));
  const first = view.progress.project(running, 2000);
  expect(first.percent).toBe(16);
  expect(view.progress.project(running, 1000).value).toBe(first.value);
  const paused: TaskProgress = {
    ...base,
    status: "waiting",
    revision: 2,
    activeMs: 550,
    attention: { kind: "question", since: 1550 },
  };
  view.apply(snapshot(paused));
  view.apply(snapshot(running));
  expect(view.progress.current).toEqual(paused);
  expect(view.progress.project(paused, 96000)).toMatchObject({
    value: first.value,
    elapsedMs: 550,
  });
  const other = { ...running, taskId: "next", startedAt: 3000 };
  view.apply(snapshot(other));
  view.apply(snapshot(stopped));
  expect(view.progress.current).toEqual(other);
  expect(view.progress.project(other, 1000).percent).toBe(10);
  view.coreLost();
  expect(view.progress.current).toBeUndefined();
});

test("restored tasks hide stale outcomes, retain live work and ignore old dismissal callbacks", () => {
  const view = new TaskView({ checkpointSaved() {} });
  view.restore([snapshot(running), snapshot(stopped)]);
  expect(view.progress.current).toBeUndefined();
  view.apply(snapshot(running));
  expect(view.progress.current).toBeUndefined();
  view.reset();
  view.restore([snapshot(running)]);
  expect(view.progress.current).toEqual(running);
  view.apply(snapshot(stopped));
  expect(view.progress.current).toEqual(stopped);
  const resumed = { ...running, revision: 3 };
  view.apply(snapshot(resumed));
  view.progress.dismiss(stopped);
  expect(view.progress.current).toEqual(resumed);
  view.apply(snapshot({ ...stopped, status: "unverified", revision: 4 }));
  view.begin("A new task");
  expect(view.progress.current).toBeUndefined();
});

test("optional counts, ETA and watchdog labels use the active locale and preserve user content", () => {
  expect(progressCount(undefined)).toBeUndefined();
  expect(progressCount({ unit: "rounds", done: 0 })).toBeUndefined();
  expect(progressCount({ unit: "files", done: 4 })).toEqual({ label: "Файлы", count: 4 });
  expect(progressCount({ unit: "steps", done: 0, total: 5 })?.count).toBe("0/5");
  expect(progressTime(59999)).toBe("1 мин");
  expect(remainingTime({ lowMs: 0, highMs: 18500 })).toBe("≤ 19 с");
  expect(remainingTime({ lowMs: 42000, highMs: 72000 })).toBe("42 с – 1 мин 12 с");
  expect(progressLabel({ ...base, step: "<example>" })).toBe("<example>");
  expect(progressLabel({ ...base, attention: { kind: "looping", since: 1 } })).toBe(
    "Действия повторяются",
  );
  expect(progressLabel({ ...base, status: "unverified" })).toBe("Завершение не подтверждено");
});

test("a carried progress snapshot does not duplicate the final Talker answer on reload", () => {
  const journal = new Journal();
  const sessionId = "chat";
  const start = {
    type: "session.started",
    sessionId,
    provider: "test",
    model: "test",
    role: "talker",
  } as const;
  const prompt = journal.stamp({ ...start, prompt: "Compare sources" });
  const progress = journal.stamp({ type: "task.progress", sessionId, progress: running });
  const wake = journal.stamp({ ...start, prompt: "", internal: true });
  const answer = journal.stamp({
    type: "message.finished",
    sessionId,
    text: "Comparison prepared",
    reasoning: "",
    toolCalls: [],
  });
  // The core replays the current run and the progress carried into it.
  const replay = { sessionId, events: [progress, wake, answer], seq: 4, running: false };
  expect(attachedEvents([prompt, wake, answer], replay)).toEqual([prompt, progress, wake, answer]);
  // If persistence is still catching up, the previous user run must survive.
  expect(attachedEvents([prompt], replay)).toEqual([prompt, progress, wake, answer]);
});
