import { BufferAttribute, BufferGeometry, Color } from "three";
import { seeded } from "../games/random";
import { LOOP, LOOP_POINTS, NECK, NECK_POINTS, type Tail } from "./specs";

/** Rings along a tail: place in segment units, then how wide and how thick there. Three or more to a segment, so a bend reads as a curve. */
const BODY: ReadonlyArray<readonly [number, number, number]> = Array.from(
  { length: 41 },
  (_, i) => {
    const s = (i * 11.25) / 40;
    return [
      s,
      s < 0.9 ? 0.7 + s / 3 : s < 4 ? 1 : s < 10 ? 1 - (s - 4) * 0.014 : 0.916 - (s - 10) * 0.09,
      1,
    ] as const;
  },
);
const KNOT: ReadonlyArray<readonly [number, number, number]> = [
  [11.25, 0.8, 1],
  [11.45, 0.9, 1.5],
  [11.55, 1.15, 2.6],
  [11.7, 1.2, 2.9],
  [11.85, 0.9, 2],
  [11.93, 0.6, 1.1],
];

/** Across the strap: both cut edges and a slightly raised spine, as across, up and the normal there. */
const ACROSS: ReadonlyArray<readonly [number, number, number, number]> = [
  [-1, -0.6, -0.55, 1],
  [0, 0.9, 0, 1],
  [1, -0.6, 0.55, 1],
];
/** The knot's second ribbon, upright, so it has a body from every side. */
const UPRIGHT: ReadonlyArray<readonly [number, number, number, number]> = [
  [0, -1, 1, -0.4],
  [0, 1, 1, 0.4],
];

export function strapGeometry(tails: readonly Tail[]): BufferGeometry {
  const data = {
    position: [] as number[],
    normal: [] as number[],
    color: [] as number[],
    uv: [] as number[],
    size: [] as number[],
    row: [] as number[],
    kind: [] as number[],
    lay: [] as number[],
  };
  /** Which way round the binding a tail sits, and its turn per segment. */
  let lay: [number, number] = [0, 0];
  const index: number[] = [];
  const random = seeded(11);
  const tone = new Color();

  function vertex(
    s: number,
    across: number,
    up: number,
    na: number,
    nu: number,
    along: number,
    v: number,
    w: number,
    t: number,
    row: number,
    kind: number,
    light = 1,
  ): number {
    data.position.push(s, across, up);
    data.normal.push(0, na, nu);
    data.color.push(tone.r * light, tone.g * light, tone.b * light);
    data.uv.push(along, v);
    data.size.push(w, t);
    data.row.push(row);
    data.kind.push(kind);
    data.lay.push(lay[0], lay[1]);
    return data.row.length - 1;
  }

  tails.forEach((tail, row) => {
    const metres = tail.length / 12;
    const shift = random();
    // No two hides took the dye quite alike.
    const dye = 0.78 + random() * 0.45;
    const stitched = row % 6 === 1 ? 0.2 : 0;
    tone.set(tail.tone).multiplyScalar(dye);
    // Flat side out of the binding.
    lay = [tail.angle + Math.PI / 2, tail.twist / 12];
    const ribbon = (
      rings: typeof BODY,
      section: typeof ACROSS,
      kind: number,
      light: number,
    ): void => {
      let before: number[] | undefined;
      for (const [s, width, thick] of rings) {
        const ring = section.map(([across, up, na, nu], side) =>
          vertex(
            s,
            across,
            up,
            na,
            nu,
            s * metres,
            shift + side * 0.13,
            tail.width * width,
            tail.thick * thick,
            row,
            kind,
            light,
          ),
        );
        if (before)
          for (let k = 0; k + 1 < ring.length; k++)
            index.push(
              before[k]!,
              ring[k]!,
              before[k + 1]!,
              before[k + 1]!,
              ring[k]!,
              ring[k + 1]!,
            );
        before = ring;
      }
    };
    ribbon(BODY, ACROSS, stitched, 1);
    ribbon(KNOT, ACROSS, 0, 0.9);
    ribbon(KNOT, UPRIGHT, 0, 0.75);
    // Five loose ends past the knot.
    for (let i = 0; i < 5; i++) {
      const spread = (i - 2) * 0.62 + (random() - 0.5) * 0.4;
      const reach = 12.15 + random() * 0.3;
      const lift = (random() - 0.5) * 2.4;
      const a = vertex(
        11.9,
        spread * 0.25 - 0.28,
        0,
        0,
        1,
        11.9 * metres,
        shift,
        tail.width,
        tail.thick * 2,
        row,
        0,
        0.9,
      );
      const b = vertex(
        11.9,
        spread * 0.25 + 0.28,
        0,
        0,
        1,
        11.9 * metres,
        shift + 0.1,
        tail.width,
        tail.thick * 2,
        row,
        0,
        0.9,
      );
      const c = vertex(
        reach,
        spread * 1.3,
        lift,
        0,
        1,
        reach * metres,
        shift + 0.05,
        tail.width,
        tail.thick * 2,
        row,
        0,
        1.15,
      );
      index.push(a, b, c, a, c, b);
    }
  });

  /** A round braided length, with wraps of thread as `bands`: from, to, radius, tone. */
  function tube(
    row: number,
    kind: number,
    points: number,
    length: number,
    sides: number,
    rings: number,
    radius: number,
    colour: number,
    bands: ReadonlyArray<readonly [number, number, number, number]>,
  ): void {
    const span = points - 1;
    const sweep = (
      from: number,
      to: number,
      count: number,
      r: number,
      hex: number,
      plait: number,
    ): void => {
      tone.set(hex);
      let before: number[] | undefined;
      for (let j = 0; j <= count; j++) {
        const s = from + ((to - from) * j) / count;
        const ring = Array.from({ length: sides + 1 }, (_, k) => {
          const a = (k / sides) * Math.PI * 2;
          const x = Math.cos(a),
            y = Math.sin(a);
          return vertex(s, x, y, x, y, (s / span) * length, a, r, r, row, plait);
        });
        if (before)
          for (let k = 0; k < sides; k++)
            index.push(
              before[k]!,
              ring[k]!,
              before[k + 1]!,
              before[k + 1]!,
              ring[k]!,
              ring[k + 1]!,
            );
        before = ring;
      }
    };
    sweep(0, span, rings, radius, colour, kind);
    for (const [from, to, r, hex] of bands) sweep(from, to, 6, r, hex, kind);
  }
  const neck = tails.length;
  lay = [0, 0];
  tube(neck, 1, NECK_POINTS, NECK, 12, 22, 0.0088, 0x93401e, [
    [0, 0.45, 0.0112, 0xc8862c],
    [3.35, 4, 0.0108, 0xc8862c],
    [3.95, 4.12, 0.0085, 0x3a150e],
  ]);
  tube(neck + 1, 2, LOOP_POINTS, LOOP, 6, 18, 0.0031, 0xc07c28, []);

  const geometry = new BufferGeometry();
  for (const [name, size] of [
    ["position", 3],
    ["normal", 3],
    ["color", 3],
    ["uv", 2],
    ["size", 2],
    ["row", 1],
    ["kind", 1],
    ["lay", 2],
  ] as const) {
    geometry.setAttribute(name, new BufferAttribute(new Float32Array(data[name]), size));
  }
  geometry.setIndex(index);
  return geometry;
}
