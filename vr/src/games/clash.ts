// Sword against sword: when the two edges meet, how far each drawn one has to give. Cutting keeps the
// real hands; only the picture is held apart, and only up to a limit, because a hand cannot be stopped.
import { Quaternion, Vector3 } from "three";

/** The distance between two edges' middle lines at which they touch. */
export const THICK = 0.025;
/** The most a drawn edge is turned away from the real one. */
export const LIMIT = (25 * Math.PI) / 180;
/** Seconds apart before a new touch rings out again. */
const AGAIN = 0.08;
const STEPS = 48;

export interface Edge {
  base: Vector3;
  tip: Vector3;
  lastBase: Vector3;
  lastTip: Vector3;
  grip: Vector3;
  live: boolean;
}

export interface Clash {
  touching: boolean;
  /** True on the frame of a new contact. */
  began: boolean;
  /** Metres per second at the point of contact: how hard it met, and how fast it slides. */
  impact: number;
  slide: number;
  at: Vector3;
  /** The directions of the two edges there. */
  along: [Vector3, Vector3];
}

const d1 = new Vector3();
const d2 = new Vector3();
const r = new Vector3();
const clamp = (k: number): number => Math.max(0, Math.min(1, k));
/** Where along each segment the last `closest` found its points, 0 to 1. */
export const along = { s: 0, t: 0 };

/** The nearest points of two segments. */
export function closest(
  p1: Vector3,
  q1: Vector3,
  p2: Vector3,
  q2: Vector3,
  onOne: Vector3,
  onTwo: Vector3,
): void {
  d1.subVectors(q1, p1);
  d2.subVectors(q2, p2);
  r.subVectors(p1, p2);
  const a = d1.lengthSq() || 1e-9;
  const e = d2.lengthSq() || 1e-9;
  const f = d2.dot(r);
  const c = d1.dot(r);
  const b = d1.dot(d2);
  const denom = a * e - b * b;
  let s = denom > 1e-9 ? clamp((b * f - c * e) / denom) : 0;
  let t = (b * s + f) / e;
  if (t < 0) {
    t = 0;
    s = clamp(-c / a);
  } else if (t > 1) {
    t = 1;
    s = clamp((b - c) / a);
  }
  along.s = s;
  along.t = t;
  onOne.copy(p1).addScaledVector(d1, s);
  onTwo.copy(p2).addScaledVector(d2, t);
}

const inside = (): boolean =>
  along.s > 0.001 && along.s < 0.999 && along.t > 0.001 && along.t < 0.999;

export interface Pair {
  /** World turns about each grip that hold the drawn edges apart. */
  turns: [Quaternion, Quaternion];
  state: Clash;
  update(one: Edge, two: Edge, dt: number): void;
}

export function createPair(): Pair {
  const turns: [Quaternion, Quaternion] = [new Quaternion(), new Quaternion()];
  const state: Clash = {
    touching: false,
    began: false,
    impact: 0,
    slide: 0,
    at: new Vector3(),
    along: [new Vector3(), new Vector3()],
  };
  /** From the second edge to the first: the side the first one came from. */
  const side = new Vector3();
  let known = false;
  /** Pushed through past the limit: they let go until the real edges are clear of each other. */
  let through = false;
  let apart = 1;

  const a0 = new Vector3();
  const a1 = new Vector3();
  const b0 = new Vector3();
  const b1 = new Vector3();
  const pa = new Vector3();
  const pb = new Vector3();
  const gap = new Vector3();
  const way = new Vector3();
  const lever = new Vector3();
  const axis = new Vector3();
  const va = new Vector3();
  const vb = new Vector3();
  const step = new Quaternion();

  const velocity = (edge: Edge, k: number, dt: number, out: Vector3): Vector3 =>
    out
      .subVectors(edge.tip, edge.lastTip)
      .multiplyScalar(k)
      .addScaledVector(axis.subVectors(edge.base, edge.lastBase), 1 - k)
      .divideScalar(dt || 1);

  /** Turns one edge about its grip so that the point at `at` moves by `push` along `toward`. */
  const give = (turn: Quaternion, grip: Vector3, at: Vector3, toward: Vector3, push: number) => {
    lever.subVectors(at, grip);
    const far = Math.max(0.15, lever.length());
    axis.crossVectors(lever.normalize(), toward);
    const square = axis.length();
    if (square < 1e-4) return;
    turn.premultiply(
      step.setFromAxisAngle(axis.divideScalar(square), push / (far * Math.max(0.3, square))),
    );
  };

  const turned = (edge: Edge, turn: Quaternion, base: Vector3, tip: Vector3): void => {
    base.subVectors(edge.base, edge.grip).applyQuaternion(turn).add(edge.grip);
    tip.subVectors(edge.tip, edge.grip).applyQuaternion(turn).add(edge.grip);
  };

  return {
    turns,
    state,
    update(one, two, dt) {
      turns[0].identity();
      turns[1].identity();
      state.began = false;
      if (!one.live || !two.live) {
        known = through = state.touching = false;
        apart = 1;
        return;
      }
      // Swept: stepped from the last pose to this one, so that a fast swing can not jump across.
      const travel = Math.max(one.tip.distanceTo(one.lastTip), two.tip.distanceTo(two.lastTip));
      const steps = Math.min(STEPS, 1 + Math.ceil((travel * 2) / THICK));
      let met = false;
      for (let i = 1; i <= steps; i++) {
        const k = i / steps;
        a0.lerpVectors(one.lastBase, one.base, k);
        a1.lerpVectors(one.lastTip, one.tip, k);
        b0.lerpVectors(two.lastBase, two.base, k);
        b1.lerpVectors(two.lastTip, two.tip, k);
        closest(a0, a1, b0, b1, pa, pb);
        gap.subVectors(pa, pb);
        const far = gap.length();
        if (!known) {
          side.copy(gap).normalize();
          known = true;
        }
        if (through) {
          if (far < THICK) continue;
          through = false;
          side.copy(gap).divideScalar(far);
        }
        if (far < THICK || (inside() && gap.dot(side) < 0)) {
          if (met) continue;
          met = true;
          velocity(one, along.s, dt, va).sub(velocity(two, along.t, dt, vb));
          state.impact = Math.abs(va.dot(side));
          state.slide = va.addScaledVector(side, -va.dot(side)).length();
          state.at.addVectors(pa, pb).multiplyScalar(0.5);
        } else if (!met) side.copy(gap).divideScalar(far);
      }

      let held = false;
      for (let i = 0; i < 6 && !through; i++) {
        turned(one, turns[0], a0, a1);
        turned(two, turns[1], b0, b1);
        closest(a0, a1, b0, b1, pa, pb);
        gap.subVectors(pa, pb);
        const far = gap.length();
        const same = gap.dot(side) >= 0;
        // Slid off past a tip: nothing is in the way any more.
        if (!same && !inside()) break;
        if (far < 0.004) way.copy(side);
        else way.copy(gap).divideScalar(same ? far : -far);
        const need = THICK - gap.dot(way);
        if (need <= 4e-4) break;
        held = true;
        give(turns[0], one.grip, pa, way, need / 2);
        give(turns[1], two.grip, pb, way.negate(), need / 2);
      }
      const most = 2 * Math.acos(Math.min(1, Math.min(Math.abs(turns[0].w), Math.abs(turns[1].w))));
      if (most > LIMIT) {
        through = true;
        held = false;
        turns[0].identity();
        turns[1].identity();
      }
      if (held) {
        gap.subVectors(pa, pb);
        if (gap.dot(side) > 0) side.copy(gap).normalize();
        state.at.addVectors(pa, pb).multiplyScalar(0.5);
        velocity(one, along.s, dt, va).sub(velocity(two, along.t, dt, vb));
        state.slide = va.addScaledVector(side, -va.dot(side)).length();
      }
      state.touching = (held || met) && !through;
      state.began = met && apart > AGAIN;
      apart = held || met ? 0 : apart + dt;
      state.along[0].subVectors(one.tip, one.base).normalize().applyQuaternion(turns[0]);
      state.along[1].subVectors(two.tip, two.base).normalize().applyQuaternion(turns[1]);
    },
  };
}
