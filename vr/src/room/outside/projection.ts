/**
 * The village is painted as seen from one point in the room, in angles: azimuth (positive to the
 * right of -z) and elevation. The offline painter and the window share this mapping.
 */

/** The point the layers are painted from: a seated head. */
export const EYE = [0, 1.2, 0.1] as const;

/** [degrees, pixel] pairs; between two of them pixels are spread evenly. */
export type Stops = ReadonlyArray<readonly [number, number]>;

/** Stops from [from degrees, to degrees, pixels per degree] stretches. */
export function stops(stretches: ReadonlyArray<readonly [number, number, number]>): Stops {
  const out: Array<[number, number]> = [[stretches[0]![0], 0]];
  let pixel = 0;
  for (const [from, to, density] of stretches) {
    pixel += Math.round(Math.abs(to - from) * density);
    out.push([to, pixel]);
  }
  return out;
}

export function angleAt(table: Stops, pixel: number): number {
  let i = 1;
  while (i < table.length - 1 && pixel > table[i]![1]) i++;
  const [a0, p0] = table[i - 1]!;
  const [a1, p1] = table[i]!;
  return a0 + ((pixel - p0) / (p1 - p0)) * (a1 - a0);
}

export function pixelAt(table: Stops, angle: number): number {
  let i = 1;
  const rising = table[table.length - 1]![0] > table[0]![0];
  while (i < table.length - 1 && (rising ? angle > table[i]![0] : angle < table[i]![0])) i++;
  const [a0, p0] = table[i - 1]!;
  const [a1, p1] = table[i]!;
  return p0 + ((angle - a0) / (a1 - a0)) * (p1 - p0);
}

export const RADIANS = Math.PI / 180;

/** Unit vector for an azimuth and elevation in degrees. */
export function direction(azimuth: number, elevation: number): [number, number, number] {
  const a = azimuth * RADIANS;
  const e = elevation * RADIANS;
  return [Math.sin(a) * Math.cos(e), Math.sin(e), -Math.cos(a) * Math.cos(e)];
}

/** Azimuth and elevation in degrees of a point given relative to the eye. */
export function angles(x: number, y: number, z: number): [azimuth: number, elevation: number] {
  return [Math.atan2(x, -z) / RADIANS, Math.atan2(y, Math.hypot(x, z)) / RADIANS];
}

/**
 * Something drawn at run time over the painted village: its true place in metres relative to the eye,
 * and the radius of the layer it moves on.
 */
export type Place = readonly [x: number, y: number, z: number, radius: number];
export type Point = readonly [x: number, y: number, z: number];

export interface Layer {
  /** Distance in metres at which the layer stands in front of the eye. */
  radius: number;
  az: Stops;
  el: Stops;
  width: number;
  height: number;
  /** Grid cells of `CELL` pixels that hold anything, as column + row * columns. */
  cells: number[];
  /** Lit things on this layer: pixel rectangle here, the same shape in the mask atlas, and what it is. */
  lights: Array<{
    x: number;
    y: number;
    w: number;
    h: number;
    mx: number;
    my: number;
    kind: LightKind;
    seed: number;
  }>;
}

export const CELL = 48;
/** 1 a window, 2 a lantern, 3 small coloured bulbs, 4 the chapel clock. */
export type LightKind = 1 | 2 | 3 | 4;

export interface Manifest {
  layers: Layer[];
  mask: { width: number; height: number };
  chimneys: Place[];
  /** The little fires, for flames drawn at run time. */
  fires: Place[];
  /** The figure atlas: [x, y, w, h] of the first frame, how many frames stand to its right, its height in metres. */
  figures: Record<
    string,
    { rect: readonly [number, number, number, number]; frames: number; metres: number }
  >;
  atlas: { width: number; height: number };
  /** Where the moving people go; `round` walks a circle about `from` through `to`. */
  walks: Array<{
    figure: string;
    from: Point;
    to: Point;
    radius: number;
    seconds: number;
    every: number;
    phase: number;
    round?: boolean;
  }>;
  /** Where the fireworks burst: behind the chapel. */
  burst: Place;
}
