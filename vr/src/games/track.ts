// Where things are: the lanes around the person's body and how far along the track something still is.
import type { Place } from "./types";

/** Seconds from the far end of the track to the striking plane, the last `STEADY` of them at `SPEED`. */
export const FLIGHT = 1.15;
export const STEADY = 0.72;
export const SPEED = 10.5;
const FAR = 28;
const RUSH = (FAR - SPEED * FLIGHT) / (FLIGHT - STEADY) ** 2;

/** Metres before the striking plane, `due` seconds before the beat; negative once past it. */
export function ahead(due: number): number {
  const early = Math.max(0, due - STEADY);
  return SPEED * due + RUSH * early * early;
}

export const smooth = (k: number): number => {
  const t = Math.max(0, Math.min(1, k));
  return t * t * (3 - 2 * t);
};

export interface Lanes {
  /** Middle of the body. */
  x: number;
  /** Between columns. */
  spacing: number;
  /** Hip, chest and over the eyes. */
  rows: [number, number, number];
  /** Where the blades meet things. */
  plane: number;
}

/** `widen` 0 to 1 is how far lazy wrists push the lanes apart. */
export function layLanes(into: Lanes, place: Place, widen: number): Lanes {
  const { eye, seated, reach } = place;
  into.x = place.spot.x;
  // Arms are as long on a chair and in a small room, so the lanes stay as wide.
  into.spacing = 0.95 * reach * (1 + 0.12 * widen);
  into.rows[0] = (seated ? eye - 0.48 : eye * 0.5) - 0.06 * widen;
  into.rows[1] = seated ? eye - 0.08 : eye * 0.81;
  into.rows[2] = (seated ? eye + 0.32 : eye * 1.12) + 0.06 * widen;
  // Far enough that the outer half of the blade meets it with the arm two thirds to fully stretched.
  into.plane = place.head.z - (0.36 + 1.33 * reach);
  return into;
}
