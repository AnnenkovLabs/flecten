import { expect, test } from "bun:test";
import { Vector3 } from "three";
import { createPair, type Edge } from "./clash";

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
  let began = 0;
  while (y > 0.3) {
    y -= speed / 72;
    step(y);
    if (pair.state.began) began++;
  }
  return { began, touching: pair.state.touching };
}

test("edges that cross spark once and pass through, at any speed", () => {
  // The last speed jumps across in one frame.
  for (const speed of [0.3, 2, 8, 30]) expect(cross(speed)).toEqual({ began: 1, touching: false });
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
