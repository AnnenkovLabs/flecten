// The movement vocabulary of the blades: each figure is a sequence of strokes the rhythm walks through.
import type { Section } from "./songs";

export type Way = "D" | "U" | "L" | "R" | "DL" | "DR" | "UL" | "UR";

/** Swing direction about z: 0 down, PI/2 right, -PI/2 left, PI up. */
export const ANGLE: Record<Way, number> = {
  D: 0,
  R: Math.PI / 2,
  L: -Math.PI / 2,
  U: Math.PI,
  DR: Math.PI / 4,
  DL: -Math.PI / 4,
  UR: (3 * Math.PI) / 4,
  UL: (-3 * Math.PI) / 4,
};

/**
 * One stroke of one hand. Columns 0 to 3 from the left, rows 0 hip, 1 chest, 2 above the eyes. A list of
 * columns is a slider, a list of rows a tower, both in the order the stroke passes them.
 */
export interface Stroke {
  hand: 0 | 1;
  col: number | readonly number[];
  row: number | readonly number[];
  way: Way;
}

export interface Figure {
  name: string;
  /** Walked through one per onset; a step holds what happens at that moment. */
  steps: ReadonlyArray<readonly Stroke[]>;
  /** Beats a stroke lasts: nearer onsets are left to the music. */
  stride?: number;
  /** The whole figure steps a column to the left, then to the right. */
  sway?: boolean;
  /** The arms cross at the same moment, one above the other. */
  cross?: boolean;
}

const MIRRORED: Record<Way, Way> = {
  D: "D",
  U: "U",
  L: "R",
  R: "L",
  DL: "DR",
  DR: "DL",
  UL: "UR",
  UR: "UL",
};

const flip = (col: number | readonly number[]): number | readonly number[] =>
  typeof col === "number" ? 3 - col : col.map((c) => 3 - c);

export const mirrorStroke = (stroke: Stroke): Stroke => ({
  hand: stroke.hand === 0 ? 1 : 0,
  col: flip(stroke.col),
  row: stroke.row,
  way: MIRRORED[stroke.way],
});

export const mirrorFigure = (figure: Figure): Figure => ({
  ...figure,
  steps: figure.steps.map((step) => step.map(mirrorStroke)),
});

type Cells = number | readonly number[];
const l = (col: Cells, row: Cells, way: Way): Stroke => ({ hand: 0, col, row, way });
const r = (col: Cells, row: Cells, way: Way): Stroke => ({ hand: 1, col, row, way });
const L = (col: Cells, row: Cells, way: Way): Stroke[] => [l(col, row, way)];
const R = (col: Cells, row: Cells, way: Way): Stroke[] => [r(col, row, way)];
/** Both arms at once, mirrored: the left hand's column and direction are given. */
const B = (col: number, row: number, way: Way): Stroke[] => [
  l(col, row, way),
  r(3 - col, row, MIRRORED[way]),
];

const f = (name: string, steps: Stroke[][], more: Partial<Figure> = {}): Figure => ({
  name,
  steps,
  ...more,
});

const sway = f("sway", [L(1, 0, "D"), R(2, 0, "D"), L(0, 2, "U"), R(3, 2, "U")]);
const tides = f("tides", [B(0, 0, "D"), B(0, 2, "U"), B(0, 1, "D"), B(0, 2, "U")]);
const doors = f("doors", [L(1, 1, "L"), R(2, 1, "R"), L(0, 2, "R"), R(3, 2, "L")]);
const bloom = f("bloom", [L(1, 2, "UL"), R(2, 2, "UR"), L(1, 0, "DR"), R(2, 0, "DL")]);
const longbow = f("long-bows", [L(1, 1, "DR"), R(2, 1, "DL"), L(0, 2, "UL"), R(3, 2, "UR")], {
  stride: 2,
});

const river = f("river", [
  L(0, 0, "D"),
  R(2, 0, "D"),
  L(0, 2, "U"),
  R(2, 2, "U"),
  L(1, 0, "D"),
  R(3, 0, "D"),
  L(1, 2, "U"),
  R(3, 2, "U"),
]);
const wings = f("wings", [L(1, 0, "DR"), R(2, 0, "DL"), L(0, 2, "UL"), R(3, 2, "UR")]);
const crossReach = f("cross-reach", [L(2, 0, "R"), R(1, 2, "L"), L(0, 2, "L"), R(3, 0, "R")]);
const stairs = f("stairs", [
  L(0, 2, "D"),
  R(3, 2, "D"),
  L(0, 0, "U"),
  R(3, 0, "U"),
  L(1, 1, "D"),
  R(2, 1, "D"),
  L(1, 2, "U"),
  R(2, 2, "U"),
]);
const shuttle = f(
  "shuttle",
  [
    L(0, 0, "D"),
    R(3, 0, "D"),
    L(0, 2, "U"),
    R(3, 2, "U"),
    L(1, 0, "D"),
    R(2, 0, "D"),
    L(1, 2, "U"),
    R(2, 2, "U"),
  ],
  { sway: true },
);
const gallop = f("gallop", [
  L(0, 0, "D"),
  R(3, 0, "D"),
  B(0, 2, "U"),
  L(1, 0, "D"),
  R(2, 0, "D"),
  B(0, 2, "U"),
]);
const sliders = f("sliders", [
  L([1, 0], 0, "L"),
  R([2, 3], 2, "R"),
  L([0, 1], 2, "R"),
  R([3, 2], 0, "L"),
]);
const paddle = f("paddle", [L(0, 0, "DL"), R(3, 0, "DR"), L(1, 2, "UR"), R(2, 2, "UL")]);

const rain = f("rain", [
  L(1, 0, "D"),
  R(2, 0, "D"),
  L(1, 2, "U"),
  R(2, 2, "U"),
  L(0, 0, "D"),
  R(3, 0, "D"),
  L(0, 2, "U"),
  R(3, 2, "U"),
]);
const windmill = f("windmill", [L(0, 0, "D"), R(2, 2, "U"), L(1, 2, "U"), R(3, 0, "D")]);
const diagonals = f("diagonals", [L(2, 0, "DR"), R(1, 0, "DL"), L(0, 2, "UL"), R(3, 2, "UR")]);
const twins = f("twins", [B(0, 0, "D"), B(0, 2, "U"), B(0, 1, "D"), B(0, 2, "U")]);
const towers = f("towers", [
  L(0, [2, 1], "D"),
  R(3, [2, 1], "D"),
  L(0, [0, 1], "U"),
  R(3, [0, 1], "U"),
]);
const scissors = f(
  "scissors",
  [[l(2, 2, "DR"), r(1, 0, "DL")], B(0, 2, "U"), [l(2, 0, "DR"), r(1, 2, "DL")], B(0, 0, "U")],
  { cross: true, stride: 1 },
);
const zigzag = f("zigzag", [
  L(0, 2, "D"),
  R(2, 0, "D"),
  L(1, 0, "U"),
  R(3, 2, "U"),
  L(1, 2, "D"),
  R(3, 0, "D"),
  L(0, 0, "U"),
  R(2, 2, "U"),
]);
const fan = f("fan", [
  L(1, 0, "D"),
  R(2, 0, "D"),
  L(0, 1, "UL"),
  R(3, 1, "UR"),
  L(1, 2, "DR"),
  R(2, 2, "DL"),
  L(0, 2, "U"),
  R(3, 2, "U"),
]);

const circles = f("circles", [L(0, 2, "UL"), R(3, 2, "UR"), L(1, 0, "DR"), R(2, 0, "DL")]);
const reach = f("reach", [B(0, 2, "U"), B(0, 0, "D")], { stride: 2 });
const lanterns = f("lanterns", [L(1, 2, "U"), R(2, 2, "U"), L(0, 0, "D"), R(3, 0, "D")], {
  stride: 2,
});
const ribbons = f("ribbons", [
  L([1, 0], 2, "L"),
  R([2, 3], 2, "R"),
  L([0, 1], 0, "R"),
  R([3, 2], 0, "L"),
]);

/** The signature move of the first drop into the peak. */
const storm = f("storm", [
  B(0, 0, "D"),
  B(0, 2, "U"),
  L(2, 0, "DR"),
  R(1, 0, "DL"),
  L(0, 2, "UL"),
  R(3, 2, "UR"),
  B(0, 1, "D"),
  B(0, 2, "U"),
]);
/** The signature move of the finale. */
const fireworks = f("fireworks", [
  B(0, 1, "D"),
  B(0, 2, "U"),
  L(0, [2, 1], "D"),
  R(3, [2, 1], "D"),
  L(0, [0, 1], "U"),
  R(3, [0, 1], "U"),
  B(0, 0, "D"),
  B(0, 2, "U"),
]);
const orbit = f("orbit", [
  B(0, 0, "D"),
  L(0, 2, "U"),
  R(3, 2, "U"),
  L(1, 0, "D"),
  R(2, 0, "D"),
  B(0, 2, "U"),
]);

export const FIGURES: Record<Section, readonly Figure[]> = {
  calm: [sway, bloom, tides, doors, longbow],
  build: [river, wings, shuttle, stairs, gallop, sliders, paddle, crossReach],
  peak: [rain, windmill, diagonals, twins, towers, scissors, zigzag, fan],
  breath: [circles, reach, lanterns, ribbons],
  // The finale quotes the drop.
  finale: [storm, rain, orbit, twins],
};

export const SIGNATURES: Partial<Record<Section, Figure>> = { peak: storm, finale: fireworks };

/** Under a beam: hip height only, so the legs keep working. */
export const LOW: Figure = f("low", [L(1, 0, "D"), R(2, 0, "D"), L(0, 0, "U"), R(3, 0, "U")]);
/** Beside a wall that covers the left half; mirrored for one on the right. */
export const BESIDE: Figure = f("beside", [L(2, 0, "D"), R(3, 0, "D"), L(2, 2, "U"), R(3, 2, "U")]);
