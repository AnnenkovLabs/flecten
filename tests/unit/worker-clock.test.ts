import { expect, test } from "bun:test";
import { workerTool } from "../../src/app/worker-tool";
import { WorkerClock } from "../../src/core/session/worker-clock";

test("one monotonic deadline survives revisions, respects shorter budgets and preserves other limits", () => {
  let now = 1000;
  const clock = new WorkerClock({ mode: "sprint" }, undefined, () => now);
  now += 42000;
  expect(clock.stamp()).toBe("[time: elapsed=42s, left=1m18s, mode=sprint]");
  expect(clock.limits({ maxTokens: 400 })).toEqual({ maxTokens: 400, maxWallClockMs: 78000 });
  expect(clock.limits({ maxWallClockMs: 200 })).toEqual({ maxWallClockMs: 200 });
  expect(clock.effort("high", ["none", "low", "high"])).toBe("low");
  expect(clock.effort("low", ["low", "medium"])).toBe("low");
  expect(clock.effort("high", [])).toBe("high");
  expect(clock.effort(undefined)).toBeUndefined();
  now += 80000;
  expect(clock.view().leftMs).toBe(0);
  expect(clock.limits().maxWallClockMs).toBe(0);
  expect(new WorkerClock({ seconds: 30 }, 5000, () => now).stamp()).toContain("left=5s");
  expect(new WorkerClock({}).stamp()).toContain("left=unlimited, mode=standard");
});

test("worker operations reject invalid clocks, missing IDs and arbitrary process IDs", () => {
  const tool = workerTool(async () => {});
  for (const seconds of [0, -2, 0.5, 86401])
    expect(tool.schema.safeParse({ operation: "start", task: "x", seconds }).success).toBe(false);
  for (const operation of ["kill", "restart", "rollback"])
    expect(tool.schema.safeParse({ operation, pid: 42 }).success).toBe(false);
});
