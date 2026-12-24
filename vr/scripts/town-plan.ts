/** The composition, seen from the chair: what stands where. Distances in metres, azimuths in degrees. */
import { RADIANS } from "../src/room/outside/projection";

export type Spot = readonly [x: number, z: number];
export const at = (azimuth: number, distance: number): Spot => [Math.sin(azimuth * RADIANS) * distance, -Math.cos(azimuth * RADIANS) * distance];

export interface CottageSpec {
  az: number;
  d: number;
  /** Turn away from facing the window, degrees. */
  turn: number;
  width: number;
  depth: number;
  wall: number;
  pitch: number;
  timber: "log" | "plank" | "frame";
  /** Gable end towards the window instead of the long side. */
  gable: boolean;
  porch: boolean;
  dormer: boolean;
  shutters: number;
  seed: number;
}

const cottage = (az: number, d: number, turn: number, width: number, depth: number, wall: number, pitch: number, timber: CottageSpec["timber"], gable: boolean, porch: boolean, dormer: boolean, shutters: number, seed: number): CottageSpec => ({ az, d, turn, width, depth, wall, pitch, timber, gable, porch, dormer, shutters, seed });

export const COTTAGES: CottageSpec[] = [
  cottage(17.5, 41, -14, 4.8, 3.8, 2.4, 46, "log", false, true, true, 0x3f6b52, 11),
  cottage(27.8, 37, -26, 4.4, 3.8, 2.4, 50, "frame", true, true, false, 0x8a3a34, 23),
  cottage(3.5, 50, 12, 5.0, 4.0, 2.5, 42, "plank", false, false, true, 0x35527c, 37),
  cottage(-8, 36, 24, 5.6, 4.2, 2.5, 44, "log", false, true, false, 0x8a3a34, 41),
  cottage(-20, 30, 30, 5.0, 3.8, 2.4, 52, "frame", true, true, false, 0x3f6b52, 53),
  cottage(-31, 43, 18, 5.6, 4.2, 2.6, 40, "log", false, false, true, 0x35527c, 67),
  cottage(37, 33, -34, 5.4, 4.0, 2.4, 44, "log", false, true, true, 0x8a3a34, 71),
  cottage(46, 48, -20, 5.0, 3.8, 2.4, 48, "plank", true, false, false, 0x3f6b52, 83),
  cottage(-4, 66, 8, 5.4, 4.0, 2.5, 45, "log", true, true, false, 0x35527c, 97),
  cottage(31, 68, -22, 5.4, 4.0, 2.4, 47, "frame", false, false, false, 0x8a3a34, 101),
  cottage(12, 72, -8, 5.0, 3.8, 2.4, 49, "plank", false, true, true, 0x3f6b52, 127),
  cottage(-42, 58, 30, 5.2, 3.8, 2.4, 43, "plank", false, true, false, 0x3f6b52, 113),
];

export const CHAPEL = { az: 23, d: 55, turn: -12 };
export const TREE = { az: 9.5, d: 37, height: 6 };
export const BENCH = { az: 15.2, d: 34.5, turn: 30 };
export const CAMPFIRE = { az: 13.8, d: 32.5 };
export const POND = { az: 21.6, d: 31, rx: 3.4, rz: 2.5 };
export const WELL = { az: 25.5, d: 33 };
export const SNOWMAN = { az: 18.8, d: 32 };
export const HAYSTACK = { az: -11, d: 27 };
export const SHEDS = [{ az: 31, d: 30, turn: -18, width: 2.4 }, { az: -13, d: 43, turn: 25, width: 3 }];
export const LANTERNS: Spot[] = [at(13.8, 30), at(19.6, 36), at(8, 33), at(15.5, 46), at(-13, 33), at(33, 31), at(1, 43), at(20.5, 50), at(-24, 34), at(9, 62)];

/** The brook runs across the slope from far left down to the near right. */
export const BROOK: Spot[] = [at(-38, 42), at(-20, 36), at(-6, 32), at(4, 29.5), at(11, 28), at(17, 26.5), at(25, 23), at(33, 18), at(40, 13)];
export const BRIDGE = { az: 11.6, d: 27.9 };

/** Trodden ways between the doors, the clearing and the chapel. */
export const PATHS: Spot[][] = [
  [at(16, 17), at(13.8, 22), at(11.8, 26), at(11.6, 28), at(11.8, 30), at(12, 33), at(12, 37)],
  [at(12, 33), at(17.4, 37.5)],
  [at(12, 37), at(15, 43), at(19, 48), at(22.6, 53)],
  [at(12, 33), at(18, 33.8), at(27, 34.6)],
  [at(12, 33), at(3, 36), at(-6, 33), at(-12, 32), at(-19, 27.5)],
  [at(12, 37), at(4, 47)],
  [at(18, 33.8), at(28, 31.5), at(36, 31)],
  [at(-6, 33), at(-5, 46), at(-4, 62)],
  [at(15, 43), at(12.5, 55), at(12, 69)],
];
/** The road above the village, along the edge of the forest, where the sleigh passes. */
export const ROAD: Spot[] = [-62, -40, -20, 0, 18, 36, 56].map((az, i) => at(az, 72 + (i % 2) * 4));
PATHS.push(ROAD);
/** Sledge runners go along this one. */
export const SLEDGE_WAY = 4;
