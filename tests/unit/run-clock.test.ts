import { afterEach, beforeEach, expect, setSystemTime, test } from "bun:test";
import { workerTool } from "../../src/app/worker-tool";
import { RunClock } from "../../src/core/session/run-clock";

const zone = process.env.TZ;
beforeEach(() => {
  process.env.TZ = "UTC";
});
afterEach(() => {
  if (zone === undefined) delete process.env.TZ;
  else process.env.TZ = zone;
  setSystemTime();
});

test("a limit sets the deadline and only an explicit sprint sets the pace", () => {
  setSystemTime(new Date("2026-12-18T23:04:00Z"));
  const limited = new RunClock({ seconds: 10_800 }, undefined, () => 0);
  expect(limited.mode).toBe("standard");
  expect(limited.effort("high")).toBe("high");
  expect(limited.stamp()).toContain("left=3h0m, mode=standard");
  expect(limited.brief()).toContain("may take up to 3 hours, until 2026-12-19 02:04");
  expect(limited.brief()).toContain("not a request to hurry");

  const sprint = new RunClock({ mode: "sprint", seconds: 300 }, undefined, () => 0);
  expect(sprint.brief()).toContain("## Sprint");
  expect(sprint.brief()).toContain("within 5 minutes, by 2026-12-18 23:09");
  expect(sprint.brief()).not.toContain("stops this run");
  expect(new RunClock({}).brief()).toBeUndefined();
});

test("a child clock keeps the pace and the target of its parent", () => {
  let now = 0;
  const parent = new RunClock({ mode: "sprint", seconds: 300 }, undefined, () => now);
  now = 100_000;
  const child = parent.child();
  expect(child.view()).toEqual({ mode: "sprint", elapsedMs: 0, leftMs: 200_000 });
  now = 300_000;
  expect(child.view().leftMs).toBe(0);
  expect(parent.child().view().leftMs).toBe(0);
  expect(new RunClock({}, undefined, () => now).child().view().leftMs).toBeUndefined();
});

test("a sprint runs past its target and only the configured ceiling stops it", () => {
  setSystemTime(new Date("2026-12-18T23:04:00Z"));
  let now = 0;
  const sprint = new RunClock({ mode: "sprint", seconds: 300 }, undefined, () => now);
  const capped = new RunClock({ mode: "sprint", seconds: 300 }, 600_000, () => now);
  expect(capped.brief()).toContain("stops this run at 2026-12-18 23:14");
  now = 335_000;
  expect(sprint.stopMs()).toBeUndefined();
  expect(sprint.limits({ maxTokens: 400 })).toEqual({ maxTokens: 400 });
  expect(sprint.stamp()).toContain("left=0s, over=35s, mode=sprint");
  expect(sprint.child().limits()).toEqual({});
  expect(sprint.child().brief()).toContain("The target time has already passed");
  expect(capped.limits()).toEqual({ maxWallClockMs: 265_000 });
  expect(capped.child().stopMs()).toBe(265_000);
});

test("one monotonic deadline survives revisions, respects shorter budgets and preserves other limits", () => {
  let now = 1000;
  const clock = new RunClock({ mode: "sprint" }, 120_000, () => now);
  now += 42000;
  setSystemTime(new Date("2026-12-18T23:04:00Z"));
  expect(clock.stamp()).toBe("[time: now=2026-12-18 23:04, elapsed=42s, left=1m18s, mode=sprint]");
  expect(clock.limits({ maxTokens: 400 })).toEqual({ maxTokens: 400, maxWallClockMs: 78000 });
  expect(clock.limits({ maxWallClockMs: 200 })).toEqual({ maxWallClockMs: 200 });
  expect(clock.effort("high", ["none", "low", "high"])).toBe("low");
  expect(clock.effort("low", ["low", "medium"])).toBe("low");
  expect(clock.effort("high", [])).toBe("high");
  expect(clock.effort(undefined)).toBeUndefined();
  now += 80000;
  expect(clock.view().leftMs).toBe(0);
  expect(clock.limits().maxWallClockMs).toBe(0);
  expect(new RunClock({ seconds: 30 }, 5000, () => now).stamp()).toContain("left=5s");
  expect(new RunClock({}).stamp()).toContain("left=unlimited, mode=standard");
});

test("worker operations reject invalid clocks, missing IDs and arbitrary process IDs", () => {
  const tool = workerTool(async () => {});
  for (const seconds of [0, -2, 0.5, 86401])
    expect(tool.schema.safeParse({ operation: "start", task: "x", seconds }).success).toBe(false);
  for (const operation of ["kill", "restart", "rollback"])
    expect(tool.schema.safeParse({ operation, pid: 42 }).success).toBe(false);
});
