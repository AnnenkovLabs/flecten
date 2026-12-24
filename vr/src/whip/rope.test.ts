import { expect, test } from "bun:test";
import { createBundle } from "./bundle";
import { createPose } from "./sim";
import { leaderStraps, SEGMENTS, TAIL_POINTS } from "./specs";
import { FIRST_TAIL } from "./strands";
import { createWorld } from "./world";

const along = (points: Float64Array, first: number): number => {
  let sum = 0;
  for (let i = first; i < first + SEGMENTS; i++)
    sum += Math.hypot(
      points[i * 3 + 3]! - points[i * 3]!,
      points[i * 3 + 4]! - points[i * 3 + 1]!,
      points[i * 3 + 5]! - points[i * 3 + 2]!,
    );
  return sum;
};

test("a violent swing with 50 ms frames leaves the straps finite and as long as they are", () => {
  const bundle = createBundle();
  const world = createWorld();
  world.table(0, 0.72, -0.74, 0);
  world.soft = 2;
  const pose = createPose();
  pose.y = 1.1;
  bundle.reset(pose);
  let worst = 0;
  for (let frame = 0; frame < 200; frame++) {
    const dt = frame % 3 === 0 ? 0.05 : 1 / 72;
    // Wide, fast circles of hand and wrist, with a tracking jump in the middle.
    const turn = frame * 0.9;
    pose.x = Math.sin(turn) * 0.4 + (frame === 90 ? 2 : 0);
    pose.y = 1.1 + Math.cos(turn * 1.3) * 0.3;
    pose.z = -0.4 + Math.sin(turn * 0.7) * 0.35;
    pose.ax = Math.cos(turn);
    pose.ay = Math.sin(turn);
    pose.az = 0;
    pose.sx = -Math.sin(turn);
    pose.sy = Math.cos(turn);
    world.place(0, -0.06, 0.85, -0.85, 0.06);
    world.place(1, 0.06, 0.85, -0.85, 0.06);
    bundle.advance(dt, pose, world);
    expect(bundle.echo.at.every(Number.isFinite)).toBe(true);
    expect(bundle.strands.at.every(Number.isFinite)).toBe(true);
    bundle.tails.forEach((tail, t) => {
      worst = Math.max(worst, Math.abs(along(bundle.echo.at, t * TAIL_POINTS) / tail.length - 1));
    });
    for (let l = 0; l < 8; l++)
      worst = Math.max(
        worst,
        Math.abs(
          along(bundle.strands.at, bundle.strands.start[FIRST_TAIL + l]!) /
            leaderStraps()[l]!.length -
            1,
        ),
      );
  }
  expect(worst).toBeLessThan(0.1);
});
