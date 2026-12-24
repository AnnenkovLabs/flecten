import type { Mate } from "../contracts";
import type { Channel, Pose } from "./channels";

export type Gesture = Parameters<Mate["play"]>[0];

export const DURATION: Record<Gesture, number> = {
  wave: 2,
  nod: 0.9,
  hop: 0.85,
  wince: 1.3,
  shrug: 1.5,
  present: 2.6,
};

const ease = (x: number): number => {
  const t = Math.min(1, Math.max(0, x));
  return t * t * (3 - 2 * t);
};
const bump = (x: number, centre: number, width: number): number =>
  Math.exp(-(((x - centre) / width) ** 2));

/** A one-off laid over the mood. Returns how high off the seat it is, in body heights. */
export function applyGesture(
  name: Gesture,
  age: number,
  user: number,
  scene: number,
  target: Pose,
): number {
  const u = age / DURATION[name];
  const weight = ease(u / 0.16) * ease((1 - u) / 0.22);
  const to = (key: Channel, value: number): void => {
    target[key] += (value - target[key]) * weight;
  };
  let height = 0;
  switch (name) {
    case "wave":
      to("facing", user);
      to("rLift", 1.05 + Math.sin(age * 12) * 0.36);
      to("rReach", 0.3);
      to("rBend", 0.1);
      to("rCurl", Math.sin(age * 12 - 0.9) * 0.55);
      to("rStretch", 1.12);
      to("roll", -0.12);
      to("smile", 1);
      to("open", 0.28);
      to("lidLow", 0.75);
      to("browRaise", 0.6);
      break;
    case "nod":
      target.pitch += Math.sin(u * Math.PI * 4) * 0.24 * (1 - u * 0.5);
      to("smile", 0.8);
      to("lidLow", 0.45);
      break;
    case "hop": {
      // Crouch, leap, stretch, land and settle.
      const air = Math.min(1, Math.max(0, (u - 0.18) / 0.62));
      height = 0.34 * 4 * air * (1 - air);
      target.squash +=
        -0.16 * bump(u, 0.12, 0.08) + 0.11 * bump(u, 0.34, 0.12) - 0.14 * bump(u, 0.83, 0.07);
      to("rLift", 0.85);
      to("lLift", 0.85);
      to("rReach", 0.2);
      to("lReach", 0.2);
      to("smile", 1);
      to("open", 0.55);
      to("lidLow", 0.8);
      to("facing", user);
      break;
    }
    case "wince":
      to("lidUp", 0.72);
      to("lidLow", 0.55);
      to("browWorry", 1);
      to("browRaise", -0.15);
      to("smile", -0.75);
      to("pitch", -0.17);
      to("squash", 0.9);
      // Arms pull in low: the flinch must not hide the face.
      to("rReach", 0.6);
      to("lReach", 0.6);
      to("rBend", 0.45);
      to("lBend", 0.45);
      to("rLift", -0.75);
      to("lLift", -0.75);
      break;
    case "shrug":
      to("facing", user);
      to("rLift", 0.35);
      to("lLift", 0.35);
      to("rReach", 0.55);
      to("lReach", 0.55);
      to("rCurl", 0.8);
      to("lCurl", 0.8);
      to("roll", 0.13);
      to("squash", 0.93);
      to("browRaise", 0.95);
      to("browWorry", 0.55);
      to("smile", -0.15);
      to("shift", -0.03);
      break;
    case "present": {
      // Looks at it, sweeps an arm towards it, then checks the person saw.
      const sweep = ease((u - 0.08) / 0.3);
      to("facing", u < 0.62 ? scene * 0.35 : user);
      to("rLift", -0.75 + sweep * 0.55);
      to("rReach", 0.35 - sweep * 0.25);
      to("rBend", 0.45 * (1 - sweep));
      to("rStretch", 1.16);
      to("browRaise", 0.6);
      to("smile", 0.9);
      to("open", u > 0.62 ? 0.2 : 0);
      to("pitch", u < 0.62 ? 0.16 : 0.02);
      break;
    }
  }
  return height;
}
