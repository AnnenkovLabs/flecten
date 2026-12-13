import { expect, test } from "bun:test";
import {
  projectTaskProgress,
  TASK_PROGRESS_CAP,
  TaskProgressSchema,
} from "../../shared/task-progress";
import { type ProgressObservation, TaskProgressEstimator } from "../../src/core/progress/estimator";

/** Feeds observations at their offsets and records what a client would show around each one. */
function run(steps: Array<[ProgressObservation, number]>) {
  const estimator = new TaskProgressEstimator("task", 0);
  const shown: number[] = [0];
  let now = 0;
  for (const [observation, afterMs] of steps) {
    now += afterMs;
    shown.push(projectTaskProgress(estimator.progress, now).value);
    estimator.observe(observation, now);
    TaskProgressSchema.parse(estimator.progress);
    shown.push(projectTaskProgress(estimator.progress, now).value);
  }
  return { estimator, shown, now };
}

const rising = (values: number[]) =>
  values.every((value, index) => index === 0 || value >= (values[index - 1] ?? 0) - 1e-12);

test("the bar never goes back when the plan grows or finished work is reopened", () => {
  const { estimator, shown, now } = run([
    [{ type: "activity" }, 2_000],
    [{ type: "planned", completed: 0, remaining: 3, step: "Add parser" }, 3_000],
    [{ type: "edited", paths: ["a.ts"] }, 40_000],
    [{ type: "planned", completed: 1, remaining: 2 }, 5_000],
    [{ type: "planned", completed: 1, remaining: 6 }, 60_000],
    [{ type: "planned", completed: 4, remaining: 3 }, 90_000],
    [{ type: "checked", passed: false }, 5_000],
    [{ type: "checked", passed: true }, 20_000],
    [{ type: "planned", completed: 7, remaining: 0 }, 30_000],
    [{ type: "claimed" }, 1_000],
    [{ type: "reopened", reason: "revising" }, 15_000],
    [{ type: "edited", paths: ["b.ts"] }, 30_000],
    [{ type: "checked", passed: true }, 10_000],
    [{ type: "claimed" }, 1_000],
  ]);
  expect(rising(shown)).toBe(true);
  expect(Math.max(...shown)).toBeLessThanOrEqual(TASK_PROGRESS_CAP);
  expect(estimator.progress.phase).toBe("reviewing");
  estimator.observe({ type: "gate", gate: "review", passed: true }, now);
  estimator.observe({ type: "settled", outcome: "approved" }, now + 1_000);
  expect(estimator.progress).toMatchObject({ status: "complete", value: 1, confirmed: 1 });
});

test("an approved task whose last edit no check covered stops at the cap", () => {
  const { estimator } = run([
    [{ type: "edited", paths: ["a.ts"] }, 5_000],
    [{ type: "claimed" }, 5_000],
    [{ type: "settled", outcome: "approved" }, 1_000],
  ]);
  expect(estimator.progress).toMatchObject({ status: "unverified", value: TASK_PROGRESS_CAP });
});

test("time alone never carries the bar past the step in progress", () => {
  const { estimator } = run([[{ type: "planned", completed: 0, remaining: 4 }, 1_000]]);
  const { confirmed, drift } = estimator.progress;
  expect(drift).toBeDefined();
  const hoursLater = projectTaskProgress(estimator.progress, 36_000_000).value;
  expect(hoursLater).toBeGreaterThan(confirmed);
  expect(hoursLater).toBeLessThan(confirmed + (TASK_PROGRESS_CAP - confirmed) / 4);
});

test("a wait for the user freezes the bar and the clock", () => {
  const { estimator } = run([
    [{ type: "activity" }, 1_000],
    [{ type: "waiting", kind: "approval" }, 1_000],
  ]);
  const waiting = estimator.progress;
  expect(waiting).toMatchObject({ status: "waiting", attention: { kind: "approval" } });
  expect(projectTaskProgress(waiting, 600_000)).toMatchObject({
    value: waiting.value,
    elapsedMs: waiting.activeMs,
  });
});

test("parallel activities share one round, a model estimate is bounded and cannot supply proof", () => {
  const task = new TaskProgressEstimator("id", 0);
  for (let i = 0; i < 20; i++) task.observe({ type: "activity" }, 0);
  task.observe({ type: "round" }, 100);
  const before = task.progress;
  expect(before).toMatchObject({ rounds: 1, basis: "activity", confirmed: 0 });
  task.observe({ type: "estimate", confidence: "high", percent: 95 }, 100);
  expect(task.progress.value).toBeLessThanOrEqual(before.value + 0.15);
  expect(task.progress.confirmed).toBe(0);
  task.observe({ type: "attention", kind: "looping" }, 200);
  const stalled = task.progress;
  expect(projectTaskProgress(stalled, 60000).value).toBe(stalled.value);
  task.observe({ type: "claimed" }, 60001);
  task.observe({ type: "settled", outcome: "approved" }, 60002);
  expect(task.progress).toMatchObject({ status: "unverified", value: 0.95 });
});

test("criteria work without todo, repeated reports cannot earn credit, ETA needs two samples", () => {
  const task = new TaskProgressEstimator("id", 0);
  const report = (completed: number, at: number) =>
    task.observe({ type: "planned", unit: "criteria", completed, remaining: 5 - completed }, at);
  report(0, 0);
  report(1, 10000);
  const first = task.progress;
  expect(first.eta).toBeUndefined();
  report(1, 10001);
  expect(task.progress).toBe(first);
  report(2, 30000);
  expect(task.progress).toMatchObject({
    basis: "criteria",
    detail: { unit: "criteria", done: 2, total: 5 },
    eta: { lowMs: 30000, highMs: 60000 },
  });
  task.observe({ type: "planned", completed: 20, remaining: 0 }, 30001);
  expect(task.progress.detail?.unit).toBe("criteria");
});

test("an edit or revision invalidates a passing check even after review", () => {
  const { estimator } = run([
    [{ type: "edited", paths: ["file"] }, 0],
    [{ type: "checked", passed: true }, 100],
    [{ type: "claimed" }, 100],
    [{ type: "reopened", reason: "revising" }, 100],
    [{ type: "gate", gate: "review", passed: true }, 100],
    [{ type: "settled", outcome: "approved" }, 100],
  ]);
  expect(estimator.progress).toMatchObject({ status: "unverified", check: "required" });
});
