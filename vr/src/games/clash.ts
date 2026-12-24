// Sword against sword: where the two edges cross. They pass through each other; this only tells the sparks.
import { Vector3 } from "three";

/** The distance between two edges' middle lines at which they touch. */
export const THICK = 0.025;
/** Seconds apart before a new touch sparks again. */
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
  /** Metres per second at which they slide past each other. */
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

export interface Pair {
  state: Clash;
  update(one: Edge, two: Edge, dt: number): void;
}

export function createPair(): Pair {
  const state: Clash = {
    touching: false,
    began: false,
    slide: 0,
    at: new Vector3(),
    along: [new Vector3(), new Vector3()],
  };
  let apart = 1;
  const a0 = new Vector3();
  const a1 = new Vector3();
  const b0 = new Vector3();
  const b1 = new Vector3();
  const pa = new Vector3();
  const pb = new Vector3();
  const axis = new Vector3();
  const va = new Vector3();
  const vb = new Vector3();

  const velocity = (edge: Edge, k: number, dt: number, out: Vector3): Vector3 =>
    out
      .subVectors(edge.tip, edge.lastTip)
      .multiplyScalar(k)
      .addScaledVector(axis.subVectors(edge.base, edge.lastBase), 1 - k)
      .divideScalar(dt || 1);

  return {
    state,
    update(one, two, dt) {
      state.began = false;
      if (!one.live || !two.live) {
        state.touching = false;
        apart = 1;
        return;
      }
      // Swept: stepped from the last pose to this one, so that a fast swing can not jump across.
      const travel = Math.max(one.tip.distanceTo(one.lastTip), two.tip.distanceTo(two.lastTip));
      const steps = Math.min(STEPS, 1 + Math.ceil((travel * 2) / THICK));
      let met = false;
      for (let i = 1; i <= steps && !met; i++) {
        const k = i / steps;
        a0.lerpVectors(one.lastBase, one.base, k);
        a1.lerpVectors(one.lastTip, one.tip, k);
        b0.lerpVectors(two.lastBase, two.base, k);
        b1.lerpVectors(two.lastTip, two.tip, k);
        closest(a0, a1, b0, b1, pa, pb);
        if (pa.distanceTo(pb) >= THICK) continue;
        met = true;
        state.slide = velocity(one, along.s, dt, va)
          .sub(velocity(two, along.t, dt, vb))
          .length();
        state.at.addVectors(pa, pb).multiplyScalar(0.5);
      }
      state.touching = met;
      state.began = met && apart > AGAIN;
      apart = met ? 0 : apart + dt;
      state.along[0].subVectors(one.tip, one.base).normalize();
      state.along[1].subVectors(two.tip, two.base).normalize();
    },
  };
}
