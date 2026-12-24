// The field, as big as the arms: where things top out and where they rise from. A top lies on a sphere
// round the shoulder of the hand it is thrown for, so the arm meets it in the outer half of the blade.
import type { Vector3 } from "three";
import type { Place } from "../types";
import { KINDS } from "./kinds";
import type { Throw } from "./waves";

/** Gravity of the fruit: a big one hangs at its top for about half a second. */
export const FALL = 3.2;
/** Metres out at which they come up, out of the snow drifted over the ledge: well beyond the blade. */
export const START = 2.2;
/** How fast the air takes their speed over the ground: they come in fast from afar and hang at the top. */
export const DRAG = 1.5;
/** Metres from the middle of the body to a shoulder, and below the eyes. */
export const SHOULDER = { side: 0.18, below: 0.24 };
/** Metres between the lowest and the highest top of a standing person. */
export const SPAN = 1;
/** A blade starts this far from the grip. */
export const HILT = 0.085;

/** Shoulder to fruit: a stretched arm has it half way up the blade, a bent one nearer the tip. */
export const meet = (reach: number): number => HILT + 0.75 * reach + 0.8;

/** Degrees to either side nothing passes, so every fruit is in view without turning the head. */
export const WIDEST = 42;

/** Degrees aside for a top: high ones clear of the face, low ones from as near as `least`. */
export const aside = (random: () => number, up: number, least = 8): number => {
  const near = up > 0.5 ? 20 : least;
  return near + random() * (WIDEST - 2 - near);
};

/** Degrees at which it comes up: well to one side of its top, so that arcs slant and cross. */
export const comesFrom = (random: () => number, bearing: number): number => {
  const slant = (14 + random() * 22) * (random() < 0.5 ? -1 : 1);
  return Math.abs(bearing + slant) > 52 ? bearing - slant : bearing + slant;
};

/** From the hip to a hand above the head, seated from the lap; straight ahead stays under the chin. */
export function heightOf(what: Pick<Throw, "bearing" | "height">, place: Place): number {
  const y = place.seated
    ? place.eye - 0.52 + what.height * 0.8
    : place.eye - 0.68 + what.height * SPAN;
  return Math.abs(what.bearing) < 20 ? Math.min(y, place.eye - 0.3) : y;
}

export function topOf(
  what: Pick<Throw, "bearing" | "height" | "hand">,
  place: Place,
  out: Vector3,
): Vector3 {
  const turn = (what.bearing * Math.PI) / 180;
  const y = heightOf(what, place);
  const side = (what.hand * 2 - 1) * SHOULDER.side;
  const up = y - (place.eye - SHOULDER.below);
  const far =
    side * Math.sin(turn) +
    Math.sqrt(meet(place.reach) ** 2 - up ** 2 - (side * Math.cos(turn)) ** 2);
  return out.set(place.head.x + Math.sin(turn) * far, y, place.head.z - Math.cos(turn) * far);
}

/** Deep enough that the whole of it, crown and fuse too, is under the boards before it rises. */
export const belowOf = (what: Pick<Throw, "kind" | "bomb">): number =>
  what.bomb ? -0.3 : -2 * KINDS[what.kind]!.h * KINDS[what.kind]!.grow;
