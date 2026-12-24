// Judging a cut like the real thing does: how far the blade swung before and after it, and how near the middle.
import { Vector3 } from "three";
import type { Points } from "./types";

const BEFORE = (100 * Math.PI) / 180;
const AFTER = (60 * Math.PI) / 180;
/** Radians a second under which the blade counts as standing still. */
const STILL = 0.9;
const FOLLOW = 0.25;
/** Metres from the middle at which the aim is worth nothing, unless the thing that is cut has its own. */
const RIM = 0.24;
/** Metres the fist travels in a swing of the whole arm; from the wrist alone a cut brings half. */
const ARM = 0.3;

const quality = (
  before: number,
  after: number,
  miss: number,
  travel: number,
  rim: number,
): number =>
  (0.45 * Math.min(1, before / BEFORE) +
    0.25 * Math.min(1, after / AFTER) +
    0.3 * Math.max(0, 1 - miss / rim)) *
  (0.5 + 0.5 * Math.min(1, travel / ARM));

interface Arm {
  last: Vector3;
  step: Vector3;
  /** Radians of the sweep going on now, and which sweep it is. */
  run: number;
  sweep: number;
  /** Where the fist was, and the metres it went in this sweep. */
  fist: Vector3;
  travel: number;
}

interface Waiting {
  hand: number;
  sweep: number;
  before: number;
  /** `run` at the cut. */
  from: number;
  after: number;
  travel: number;
  miss: number;
  worth: number;
  age: number;
  at: Vector3;
}

export interface Judge {
  /** The blade's direction and the fist, every frame. */
  push(hand: number, direction: Vector3, fist: Vector3, dt: number): void;
  /** A right cut: its points follow once the swing is through. Returns how good it looks already. */
  cut(hand: number, miss: number, worth: number, at: Vector3): number;
  update(dt: number): void;
  clear(): void;
}

export function createJudge(points: Points, rim = RIM): Judge {
  const arms: Arm[] = [0, 1].map(() => ({
    last: new Vector3(0, 0, -1),
    step: new Vector3(),
    run: 0,
    sweep: 0,
    fist: new Vector3(),
    travel: 0,
  }));
  const pool: Waiting[] = Array.from({ length: 12 }, () => ({
    hand: 0,
    sweep: 0,
    before: 0,
    from: 0,
    after: 0,
    travel: 0,
    miss: 0,
    worth: 0,
    age: -1,
    at: new Vector3(),
  }));
  const step = new Vector3();
  const settle = (cut: Waiting): void => {
    cut.age = -1;
    const good = quality(cut.before, cut.after, cut.miss, cut.travel, rim);
    points.hit(good, cut.worth, cut.at);
  };
  return {
    push(hand, direction, fist, dt) {
      if (dt <= 0) return;
      const arm = arms[hand]!;
      const angle = arm.last.angleTo(direction);
      step.subVectors(direction, arm.last);
      const moving = angle > STILL * dt;
      // It stopped or turned back: that sweep is over.
      if (!moving || step.dot(arm.step) <= 0) {
        arm.sweep++;
        arm.run = arm.travel = 0;
      }
      if (moving) {
        arm.run += angle;
        arm.travel += arm.fist.distanceTo(fist);
      }
      arm.fist.copy(fist);
      arm.step.copy(step);
      arm.last.copy(direction);
    },
    cut(hand, miss, worth, at) {
      const arm = arms[hand]!;
      const slot = pool.find((c) => c.age < 0) ?? pool[0]!;
      if (slot.age >= 0) settle(slot);
      Object.assign(slot, { hand, miss, worth, age: 0, after: 0, travel: arm.travel });
      slot.sweep = arm.sweep;
      slot.before = slot.from = arm.run;
      slot.at.copy(at);
      // Promise the follow-through it has not had yet.
      return quality(slot.before, AFTER, miss, slot.travel * 1.6, rim);
    },
    update(dt) {
      for (const cut of pool) {
        if (cut.age < 0) continue;
        const arm = arms[cut.hand]!;
        cut.age += dt;
        const on = arm.sweep === cut.sweep;
        if (on) {
          cut.after = arm.run - cut.from;
          cut.travel = arm.travel;
        }
        if (!on || cut.age >= FOLLOW || cut.after >= AFTER) settle(cut);
      }
    },
    clear() {
      for (const cut of pool) cut.age = -1;
      for (const arm of arms) arm.run = 0;
    },
  };
}
