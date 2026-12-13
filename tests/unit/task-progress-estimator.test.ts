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
    [{ type: "explored" }, 2_000],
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
  expect(estimator.progress.phase).toBe("verify");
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
  expect(hoursLater).toBeLessThan(confirmed + (0.75 - confirmed) / 4);
});

test("a wait for the user freezes the bar and the clock", () => {
  const { estimator } = run([
    [{ type: "explored" }, 1_000],
    [{ type: "waiting", kind: "approval" }, 1_000],
  ]);
  const waiting = estimator.progress;
  expect(waiting).toMatchObject({ status: "waiting", attention: { kind: "approval" } });
  expect(projectTaskProgress(waiting, 600_000)).toMatchObject({
    value: waiting.value,
    elapsedMs: waiting.activeMs,
  });
});
