import { LOOP, LOOP_POINTS, NECK, NECK_POINTS, type Strap, TAIL_POINTS } from "./specs";

/**
 * The solved strands in one set of flat arrays: the neck first, then the wrist loop, then the straps.
 * Points are x, y, z triples; `old` is the Verlet previous position.
 */
export interface Strands {
  count: number;
  points: number;
  start: Int32Array;
  length: Int32Array;
  at: Float64Array;
  old: Float64Array;
  /** Distance to the previous point of the same strand. */
  rest: Float64Array;
  /** Inverse mass, 0 for a pinned point. */
  inverse: Float64Array;
  stiff: Float64Array;
  drag: Float64Array;
  /** Normal of whatever the point lies against, zero when free. */
  touch: Float64Array;
  /** Extra constraint passes for a strand, while it is being hit. */
  boost: Uint8Array;
}

export const NECK_STRAND = 0;
export const LOOP_STRAND = 1;
export const FIRST_TAIL = 2;

export function createStrands(straps: readonly Strap[]): Strands {
  const sizes = [NECK_POINTS, LOOP_POINTS, ...straps.map(() => TAIL_POINTS)];
  const points = sizes.reduce((sum, size) => sum + size, 0);
  const strands: Strands = {
    count: sizes.length,
    points,
    start: new Int32Array(sizes.length),
    length: Int32Array.from(sizes),
    at: new Float64Array(points * 3),
    old: new Float64Array(points * 3),
    rest: new Float64Array(points),
    inverse: new Float64Array(points),
    stiff: new Float64Array(points),
    drag: new Float64Array(points),
    touch: new Float64Array(points * 3),
    boost: new Uint8Array(sizes.length),
  };
  let at = 0;
  for (let s = 0; s < sizes.length; s++) {
    const size = sizes[s]!;
    strands.start[s] = at;
    const strap = straps[s - FIRST_TAIL];
    for (let i = 0; i < size; i++, at++) {
      const along = i / (size - 1);
      if (s === NECK_STRAND) {
        strands.rest[at] = NECK / (size - 1);
        strands.inverse[at] = i < 2 ? 0 : 0.35;
        strands.stiff[at] = 0.55;
        strands.drag[at] = 0.1;
      } else if (s === LOOP_STRAND) {
        strands.rest[at] = LOOP / (size - 1);
        strands.inverse[at] = i === 0 || i === size - 1 ? 0 : 1;
        strands.stiff[at] = 0.05;
        strands.drag[at] = 0.25;
      } else {
        strands.rest[at] = strap!.length / (size - 1);
        // Heavy at the binding, light along the strap, a little weight again in the knot.
        strands.inverse[at] = i === 0 ? 0 : i === size - 1 ? 0.85 : 0.7 + along * 0.75;
        strands.stiff[at] = (0.2 * (1 - along) ** 3 + 0.008) * strap!.stiff;
        strands.drag[at] = strap!.drag;
      }
    }
  }
  return strands;
}
