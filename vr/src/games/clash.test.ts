import { expect, test } from "bun:test";
import { Vector3 } from "three";
import { closest, createPair, type Edge, LIMIT, THICK } from "./clash";

const LONG = 1;
/** A sword lying level, its grip at `x`, pointing forward and turned `yaw` towards the middle. */
function edge(): Edge & { pose(x: number, y: number, yaw: number): void } {
  const e = {
    base: new Vector3(),
    tip: new Vector3(),
    lastBase: new Vector3(),
    lastTip: new Vector3(),
    grip: new Vector3(),
    live: true,
    pose(x: number, y: number, yaw: number) {
      e.lastBase.copy(e.base);
      e.lastTip.copy(e.tip);
      const way = new Vector3(Math.sin(yaw), 0, -Math.cos(yaw));
      e.grip.set(x, y, 0);
      e.base.copy(e.grip).addScaledVector(way, 0.085);
      e.tip.copy(e.base).addScaledVector(way, LONG);
    },
  };
  return e;
}

/** The distance between the two edges as they are drawn. */
function drawn(one: Edge, two: Edge, pair: ReturnType<typeof createPair>): number {
  const turn = (e: Edge, at: Vector3, i: 0 | 1): Vector3 =>
    at.clone().sub(e.grip).applyQuaternion(pair.turns[i]).add(e.grip);
  const a = new Vector3();
  const b = new Vector3();
  closest(
    turn(one, one.base, 0),
    turn(one, one.tip, 0),
    turn(two, two.base, 1),
    turn(two, two.tip, 1),
    a,
    b,
  );
  return a.distanceTo(b);
}

/** Crossed blades seen from above; the first one comes down through the second at `speed`. */
function cross(speed: number) {
  const one = edge();
  const two = edge();
  const pair = createPair();
  let y = 1.2;
  const step = (height: number) => {
    one.pose(-0.25, height, 0.5);
    two.pose(0.25, 1, -0.5);
    pair.update(one, two, 1 / 72);
  };
  // Twice posed, once looked at: the sweep starts where the edge already is.
  one.pose(-0.25, y, 0.5);
  two.pose(0.25, 1, -0.5);
  step(y);
  const gaps: number[] = [];
  let began = 0;
  let turns = 0;
  while (y > 0.3) {
    y -= speed / 72;
    step(y);
    if (pair.state.began) began++;
    if (pair.state.touching) {
      gaps.push(drawn(one, two, pair));
      turns = Math.max(turns, 2 * Math.acos(Math.min(1, Math.abs(pair.turns[0].w))));
    }
  }
  return { gaps, began, turns, touching: pair.state.touching };
}

test("drawn edges rest on each other and part calmly past the limit, at any speed", () => {
  for (const speed of [0.3, 2, 8]) {
    const { gaps, began, turns, touching } = cross(speed);
    expect(began).toBe(1);
    expect(touching).toBe(false);
    expect(turns).toBeLessThanOrEqual(LIMIT + 1e-6);
    if (speed < 2) expect(Math.min(...gaps)).toBeGreaterThan(THICK - 0.002);
  }
});

test("a swing that jumps across in one frame is still a clash", () => {
  const { began } = cross(30);
  expect(began).toBe(1);
});

test("edges that never meet give nothing", () => {
  const one = edge();
  const two = edge();
  const pair = createPair();
  one.pose(-0.3, 1, 0);
  two.pose(0.3, 1, 0);
  for (let i = 0; i < 20; i++) {
    one.pose(-0.3, 1, 0);
    two.pose(0.3, 1, 0);
    pair.update(one, two, 1 / 72);
    expect(pair.state.touching).toBe(false);
  }
});
