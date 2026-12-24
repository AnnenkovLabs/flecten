// The movement vocabulary of the blades, written out by hand: each motif is eight beats with its own rhythm.
//
// A cue is `beat hits`. A hit is the hand (l, r, or b for both, the right one mirroring the left), its cells
// as column and row, joined by dots when one swing takes several, and the way it is cut, laid out as on a
// keyboard: D U L R, and the diagonals q e z c around them. `beam`, `wallL` and `wallR` are walls.
//
// Every motif begins with the hands up and leaves them up, so that any may follow any other. The way in is
// the forehand, the way out the backhand towards the outer lanes: hands draw arcs, they do not pump.

export type Way = "D" | "U" | "L" | "R" | "q" | "e" | "z" | "c";

/** Swing direction about z: 0 down, PI/2 right, -PI/2 left, PI up. */
export const ANGLE: Record<Way, number> = {
  D: 0,
  R: Math.PI / 2,
  L: -Math.PI / 2,
  U: Math.PI,
  c: Math.PI / 4,
  z: -Math.PI / 4,
  e: (3 * Math.PI) / 4,
  q: (-3 * Math.PI) / 4,
};
const MIRRORED: Record<Way, Way> = {
  D: "D",
  U: "U",
  L: "R",
  R: "L",
  c: "z",
  z: "c",
  e: "q",
  q: "e",
};

/**
 * From roomy to dense. A fast song plays the first at level 1 and the second at level 2; a slow one starts
 * from the second. A newcomer gets the strokes of the first that leave time to think.
 */
export const MOTIFS: Record<string, readonly string[]> = {
  // Quiet: one hand at a time, wide and round.
  sway: ["0 l10D, 1 l01q, 2 r20D, 3 r31e, 4 l00D, 5 l11U, 6 r30D, 7 r21U"],
  lantern: ["0 l10c, 1 r20z, 2 l01q, 3 r31e, 4 l10D, 5 r20D, 6 b02U"],
  doors: ["0 b00c, 2 b00L, 4 b01R, 6 b02q"],
  crossing: ["0 l10D, 1 r10z, 2 l01q, 3 r31e, 4 r20D, 5 l20c, 6 r31e, 7 l01q"],
  ripple: ["0 r20D, 1 l10D, 2 r31U, 3 l01U, 4 r30z, 4.5 l10c, 6 r31e, 6.5 l01q"],
  bow: ["0 b11D, 2 b00U, 4 r21z, 5 l11c, 6 r31e, 7 l01q"],
  /** The music itself comes half a beat late here. */
  echo: ["0 b11.10D, 2.5 b01U, 3.5 b10D, 6.5 r31e, 7.5 l01q"],
  // Growing: the hands start to answer each other.
  steps: [
    "0 r20D, 1 l10D, 2 r31e, 3 l01q, 4 r20z, 5 l10c, 6 b01q",
    "0 r20D, 0.5 l10D, 1 r31e, 1.5 l01q, 2 r30z, 3 l00c, 4 r31e, 5 l01q, 6 b10D, 7 b01U",
  ],
  answer: [
    "0 r20D, 1 r31e, 1.5 l10D, 2.5 l01q, 4 l10D, 5 l01q, 5.5 r20D, 6.5 r31e",
    "0 r20D, 0.5 l10D, 1 r31e, 1.5 l01q, 2 r20z, 3 r31e, 4 l10D, 4.5 r20D, 5 l01q, 5.5 r31e, 6 l10c, 7 l01q",
  ],
  climb: ["0 b10D, 1 b11U, 2 b01D, 3 b02U, 4 r20D, 5 l10D, 6 r31e, 7 l01q"],
  duck: ["0 b10D, 1 b01U, 2 r20D, 3 l10D, beam 3, 4 r30U, 5 l01U, 6 b11D, 7 b02U"],
  lean: ["0 l00z r20z, 1 l11U r31U, 2 l10c r30c, 3 l01q r21q, 4 r20D, 5 l10D, 6 r31U, 7 l01U"],
  rise: [
    "0 r20D, 0.5 l10D, 1 r31U, 1.5 l01U, 2 r20D, 2.5 l10D, 3 r31U, 3.5 l11U, 4 b11.10D, 6 b01.02U",
  ],
  // The drop: big hits on the drums, runs between them.
  anthem: [
    "0 b12.11.10D, 1 b01q, 3 b11.10D, 4 b01.02U, 5 r20z, 5.5 l10c, 6 r31e, 6.5 l01q",
    "0 b12.11.10D, 1 b01q, 2 r20z, 2.5 l10c, 3 r31e, 3.5 l11U, 4 b11.10D, 5 b01.02U, 6 r20z, 6.5 l10c, 7 r31e, 7.5 l11U",
    "0 b12.11.10D, 1 b01q, 2 r20D, 2.25 l10D, 2.5 r21U, 2.75 l11U, 3 b11D, 3.5 b11U, 4 b11.10D, 5 b01.02U, 6 r20z, 6.5 l10c, 7 r31e, 7.5 l11U",
  ],
  circles: [
    "0 r20D, 0.5 l10D, 1 r31U, 1.5 l01U, 2 r30D, 2.5 l00D, 3 r21U, 3.5 l11U, 4 b10D, 6 b01.02U",
    "0 r20D, 0.5 l10D, 1 r31U, 1.5 l01U, 2 r30D, 2.5 l00D, 3 r21U, 3.5 l11U, 4 b10D, 5 b01q, 6 b00c, 7 b01.02U",
    "0 r20D, 0.25 l10D, 0.5 r21U, 0.75 l11U, 1 r30D, 1.5 l00D, 2 r21U, 2.5 l11U, 3 b10D, 4 b01q, 5 b10D, 5.5 b01U, 6 b00c, 7 b01.02U",
  ],
  mill: [
    "0 l00z r20z, 1 l11U r31U, 2 l10c r30c, 3 l01q r21q, 5 b11.10D, 6 b01.02U",
    "0 l00z r20z, 1 l11U r31U, 2 l10c r30c, 3 l01q r21q, 4 l00D r20D, 5 l11e r31e, 6 b10D, 7 b01.02U",
  ],
  sweep: [
    "0 r10z, 1 r30e, 1.5 l10D, 2.5 l01q, 3 r20D, 4 l20c, 4.5 r31e, 5 l00q, 6 b11.10D, 7 b01q",
  ],
  gates: [
    "0 b00c, 1 b00L, 2 b01R, 3 b01q, 4 r20D, 4.5 l10D, 5 r31e, 5.5 l01q",
    "0 b00c, 1 b00L, 2 b01R, 3 b01q, 4 r20D, 4.5 l10D, 5 r31e, 5.5 l11U, 6 b11.10D, 7 b02U",
    "0 b00c, 1 b00L, 2 b01R, 3 b01q, 4 r20D, 4.25 l10D, 4.5 r21U, 4.75 l11U, 5 r20z, 5.5 l10c, 6 r31e, 6.5 l11U, 7 b10D, 7.5 b11U",
  ],
  triplet: [
    "0 r20D, 0.5 l10D, 1 r31e, 1.5 l01q, 3 b11D, 4 b01U, 5 r20z, 5.5 l10c, 6 r31e, 6.5 l01q",
    "0 r20D, 0.5 l10D, 1 r31e, 1.5 l11U, 2 b10D, 3 b01q, 4 b11.10D, 5 b01U, 6 r20z, 6.5 l10c, 7 r31e, 7.5 l11U",
    "0 r20D, 0.25 l10D, 0.5 r21U, 0.75 l11U, 1 r20D, 1.25 l10D, 1.5 r21U, 1.75 l11U, 2 b11D, 3 b01q, 4 b11.10D, 5 b01U, 6 r20z, 6.5 l10c, 7 r31e, 7.5 l11U",
  ],
  towers: [
    "0 b11.10D, 1 b01U, 2 r20z, 3 r31e, 3.5 l10c, 4.5 l11U, 5 b11.10D, 6 b01.02U",
    "0 b11.10D, 1 b01U, 2 r20z, 2.5 l10c, 3 r31e, 3.5 l11U, 4 b10D, 4.5 b11U, 5 b11.10D, 6 b01.02U",
  ],
  slip: [
    "0 b10D, 1 b01U, 2 l00D, 2.5 r10D, wallR 3, 3 l01U, 3.5 r11U, 6 b11.10D, 7 b02U",
    "0 b10D, 1 b01U, 2 l00D, 2.5 r10D, wallR 3, 3 l01U, 3.5 r11U, 4 l00D, 4.5 r10D, 5 l01U, 5.5 r21e, 6 b11.10D, 7 b02U",
  ],
  dive: [
    "0 b11.10D, 1 b01q, 2 r20D, 2.5 l10D, beam 3, 3 r30U, 3.5 l00U, 5 b00c, 6 b01q",
    "0 b11.10D, 1 b01q, 2 r20D, 2.5 l10D, beam 3, 3 r30U, 3.5 l00U, 4 r20D, 4.5 l00D, 5 b01.02U, 6 b00c, 7 b01q",
  ],
  pit: [
    "0 b11.10D, 1 b01U, 2 b10D, beam 3, 3 b00U, 5 b12.11.10D, 6 b01.02U",
    "0 b11.10D, 1 b01U, 2 b10D, beam 3, 3 r30U, 3.5 l00U, 4 b10D, 5 b11U, 6 b12.11.10D, 7 b01.02U",
  ],
  scissor: [
    "0 b10D, 1 b01q, 2 r30D, 2.5 l10D, 3 r31U, 3.5 l11U, 5 b11.10D, 7 b01U",
    "0 b10D, 1 b01q, 2 r30D, 2.5 l10D, 3 r31U, 3.5 l01U, 4 l00D, 4.5 r20D, 5 l01U, 5.5 r21U, 6 b11.10D, 7 b01U",
  ],
  rolling: [
    "0 r21D, 0.5 l11D, 1 r30e, 1.5 l00q, 2 r20z, 2.5 l10c, 3 r31R, 3.5 l01L, 5 r21L, 5.5 l11R, 6 r32e, 7 l02q",
    "0 r21D, 0.5 l11D, 1 r30e, 1.5 l00q, 2 r20z, 2.5 l10c, 3 r31R, 3.5 l01L, 4 r21L, 4.5 l11R, 5 r31e, 5.5 l11q, 6 b10D, 7 b02U",
  ],
  hammer: [
    "0 b11.10D, 1 b01U, 2 b11.10D, 3 b01U, 4 b12.11.10D, 5 b01q",
    "0 b11.10D, 1 r31U, 1.5 l11U, 2 b11.10D, 3 r31U, 3.5 l11U, 4 b12.11.10D, 5 b01q, 6 b10D, 7 b01.02U",
  ],
  // The end, on its last big hit.
  last: ["0 b12.11.10D, 1 b01.02U, 2 b01.00D, 3 b01q, 4 b12.11.10D"],
};

/** One swing of one hand. */
export interface Stroke {
  beat: number;
  hand: 0 | 1;
  /** Column 0 to 3 from the left, row 0 hip, 1 chest, 2 above the eyes, in the order the swing passes them. */
  cells: ReadonlyArray<readonly [col: number, row: number]>;
  way: Way;
}

export interface Motif {
  strokes: Stroke[];
  /** -1 covers the left half, 1 the right, 0 is a beam at brow height. */
  walls: Array<{ beat: number; side: -1 | 0 | 1 }>;
}

const SIDES = { beam: 0, wallL: -1, wallR: 1 } as const;

const mirror = ({ beat, hand, cells, way }: Stroke): Stroke => ({
  beat,
  hand: hand ? 0 : 1,
  cells: cells.map(([col, row]) => [3 - col, row] as const),
  way: MIRRORED[way],
});

/** The motif as a song's map names it, a tilde for its mirror image. */
export function readMotif(name: string, density: number): Motif {
  const mirrored = name.startsWith("~");
  const versions = MOTIFS[mirrored ? name.slice(1) : name]!;
  const motif: Motif = { strokes: [], walls: [] };
  for (const cue of versions[Math.min(density, versions.length - 1)]!.split(", ")) {
    const [first, ...hits] = cue.split(" ") as [string, ...string[]];
    if (first in SIDES) {
      const side = SIDES[first as keyof typeof SIDES];
      motif.walls.push({ beat: Number(hits[0]), side: (mirrored ? 0 - side : side) as -1 | 0 | 1 });
      continue;
    }
    for (const hit of hits) {
      const stroke: Stroke = {
        beat: Number(first),
        hand: hit.startsWith("r") ? 1 : 0,
        cells: hit
          .slice(1, -1)
          .split(".")
          .map((cell) => [Number(cell[0]), Number(cell[1])] as const),
        way: hit.at(-1) as Way,
      };
      motif.strokes.push(mirrored ? mirror(stroke) : stroke);
      if (hit.startsWith("b")) motif.strokes.push(mirrored ? stroke : mirror(stroke));
    }
  }
  return motif;
}
