import { describe, expect, test } from "bun:test";
import { gazeAt } from "../../ui/src/lib/lines/mascot/gaze";
import {
  isContinuous,
  nextWake,
  type PoseInput,
  targetPose,
} from "../../ui/src/lib/lines/mascot/pose";

const input = (patch: Partial<PoseInput> = {}): PoseInput => ({
  activity: "idle",
  paused: false,
  seed: 3,
  time: 1,
  lively: true,
  still: false,
  look: null,
  hop: null,
  ...patch,
});

describe("mascot pose", () => {
  test("is a pure function of its input", () => {
    expect(targetPose(input({ time: 42.5 }))).toEqual(targetPose(input({ time: 42.5 })));
  });

  test("reduced motion shows the same still pose at any time", () => {
    for (const activity of ["idle", "thinking", "working", "waiting", "blocked"] as const)
      expect(targetPose(input({ activity, still: true, time: 5 }))).toEqual(
        targetPose(input({ activity, still: true, time: 99 })),
      );
    expect(isContinuous(input({ still: true, activity: "working" }))).toBe(false);
  });

  test("a paused line sleeps with its eyes shut, whatever it was doing", () => {
    const pose = targetPose(input({ activity: "working", paused: true }));
    expect(pose.sleep).toBe(1);
    expect(pose.lid).toBe(1);
  });

  test("small idle mascots stay still between scheduled events", () => {
    const small = input({ lively: false });
    expect(isContinuous(small)).toBe(false);
    const wake = nextWake(small);
    expect(wake).toBeGreaterThan(small.time);
    expect(Number.isFinite(wake)).toBe(true);
    expect(nextWake({ ...small, paused: true })).toBe(Number.POSITIVE_INFINITY);
  });

  test("a click hops up and comes back to rest", () => {
    const hop = { at: 10, dir: 1 };
    expect(targetPose(input({ time: 10.3, hop })).y).toBeGreaterThan(0.2);
    expect(targetPose(input({ time: 12, hop })).y).toBeLessThan(0.05);
  });
});

describe("mascot gaze", () => {
  const box = { left: 0, top: 0, width: 48, height: 48 };
  test("follows the pointer only when it is near", () => {
    expect(gazeAt(box, null)).toBeNull();
    expect(gazeAt(box, { x: 2000, y: 0 })).toBeNull();
    const near = gazeAt(box, { x: 200, y: -100 });
    expect(near?.x).toBe(1);
    expect(near?.y).toBe(1);
  });
});
