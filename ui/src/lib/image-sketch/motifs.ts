import { around, between, type Random, type Vec } from "./random";

/** What a motif may ask of the hand. Coordinates are in units of the short side. */
export interface Hand {
  random: Random;
  wide: number;
  tall: number;
  /** Direction the light comes from, shared by every shaded side of one image. */
  light: number;
  line(path: readonly Vec[], nib: number, haste: number, accent?: boolean): void;
  rest(from: number, to: number): void;
}

export interface Place {
  x: number;
  y: number;
  size: number;
  accent: boolean;
}

export type Motif = (hand: Hand, place: Place) => void;

const mix = (a: Vec, b: Vec, t: number): Vec => [
  a[0] + (b[0] - a[0]) * t,
  a[1] + (b[1] - a[1]) * t,
];

/** Short parallel marks from one edge towards another. No two are the same length or angle. */
function shade({ random, line, rest }: Hand, edge: readonly [Vec, Vec], toward: Vec): void {
  const marks = Math.round(between(random, 6, 15));
  let along = between(random, 0.02, 0.12);
  const deep = between(random, 0.3, 0.8);
  for (let i = 0; i < marks && along < 0.98; i += 1) {
    const from = mix(edge[0], edge[1], along);
    const reach = deep * between(random, 0.6, 1.1) * (1 - 0.45 * along);
    const to: Vec = [
      from[0] + toward[0] * reach + around(random, 0, 0.012),
      from[1] + toward[1] * reach + around(random, 0, 0.012),
    ];
    const bow = around(random, 0, 0.012);
    line([from, mix(from, [to[0] + bow, to[1] - bow], 0.5), to], 0.0032, 2.1);
    along += between(random, 0.6, 1.4) / marks;
  }
  rest(160, 420);
}

/** A rounded volume, searched for with more than one turn. */
const round: Motif = (hand, { x, y, size, accent }) => {
  const { random, light } = hand;
  const stretch = between(random, 0.6, 1.7);
  const tilt = around(random, 0, 0.9);
  const phase: Vec = [random() * 6.3, random() * 6.3];
  const at = (angle: number, scale = 1): Vec => {
    const swell =
      scale * (1 + 0.1 * Math.sin(angle * 2 + phase[0]) + 0.07 * Math.sin(angle * 3 + phase[1]));
    const dx = Math.cos(angle) * size * 0.72 * Math.sqrt(stretch) * swell;
    const dy = (Math.sin(angle) * size * 0.72 * swell) / Math.sqrt(stretch);
    return [
      x + dx * Math.cos(tilt) - dy * Math.sin(tilt),
      y + dx * Math.sin(tilt) + dy * Math.cos(tilt),
    ];
  };
  const from = random() * 6.3;
  const turns = between(random, 0.7, 1.7) * 6.3;
  const drift = between(random, -0.05, 0.09);
  const steps = Math.ceil(turns / 0.5);
  hand.line(
    Array.from({ length: steps + 1 }, (_, i) =>
      at(from + (turns * i) / steps, 1 + (drift * i) / steps),
    ),
    0.0054,
    1.6,
    accent,
  );
  if (random() < 0.6) {
    const again = random() * 6.3;
    const sweep = between(random, 0.8, 2);
    hand.line(
      [0, 0.33, 0.66, 1].map((t) => at(again + sweep * t, 1.07)),
      0.0042,
      1.3,
    );
  }
  if (random() < 0.7) {
    const dark = light + Math.PI - tilt;
    const a = at(dark - 0.8);
    const b = at(dark + 0.8);
    shade(hand, [a, b], [(x - (a[0] + b[0]) / 2) * 1.1, (y - (a[1] + b[1]) / 2) * 1.1]);
  }
};

/** A block in loose perspective: every edge is its own stroke and overshoots the corner. */
const block: Motif = (hand, { x, y, size, accent }) => {
  const { random } = hand;
  const w = size * between(random, 0.45, 1.05);
  const h = size * between(random, 0.55, 1.35);
  const lean = around(random, 0, 0.14) * size;
  const back: Vec = [
    size * between(random, 0.25, 0.6) * (random() < 0.5 ? -1 : 1),
    -size * between(random, 0.08, 0.34),
  ];
  const a: Vec = [x - w / 2, y + h / 2];
  const b: Vec = [x + w / 2, y + h / 2 + lean * 0.4];
  const c: Vec = [x + w / 2 + lean, y - h / 2];
  const d: Vec = [x - w / 2 + lean, y - h / 2 + lean * 0.3];
  const edge = (from: Vec, to: Vec, nib = 0.005, mark = false) => {
    const over = between(random, 0.03, 0.14);
    const start = mix(from, to, -over * random());
    const end = mix(from, to, 1 + over);
    const bow = around(random, 0, 0.012);
    const middle = mix(start, end, between(random, 0.35, 0.65));
    hand.line([start, [middle[0] + bow, middle[1] + bow], end], nib, between(random, 1.3, 2), mark);
  };
  const far = (point: Vec): Vec => [point[0] + back[0], point[1] + back[1]];
  edge(a, d, 0.0056, accent);
  edge(d, c);
  edge(b, c);
  edge(a, b);
  hand.rest(140, 460);
  const near: readonly [Vec, Vec] = back[0] > 0 ? [b, c] : [a, d];
  edge(d, far(d), 0.0042);
  edge(c, far(c), 0.0042);
  edge(far(d), far(c), 0.0042);
  edge(near[0], far(near[0]), 0.0042);
  edge(far(near[0]), far(near[1]), 0.0042);
  if (random() < 0.75) shade(hand, near, [back[0] * 0.95, back[1] * 0.95]);
};

/** Overlapping ridges that run past the frame on one side at least. */
const ridge: Motif = (hand, { y, size, accent }) => {
  const { random, wide } = hand;
  const layers = Math.round(between(random, 1.6, 3.6));
  let level = y + size * 0.2;
  for (let layer = 0; layer < layers; layer += 1) {
    const from = wide * between(random, -0.04, 0.3);
    const to = wide * between(random, 0.68, 1.04);
    const knots = Math.round(between(random, 4, 8));
    const height = size * between(random, 0.25, 0.8) * (1 - layer * 0.18);
    const path = Array.from({ length: knots + 1 }, (_, i): Vec => {
      const t = (i + (i && i < knots ? around(random, 0, 0.35) : 0)) / knots;
      return [
        from + (to - from) * t,
        level - height * random() * Math.sin(Math.PI * Math.min(1, t * 0.9 + 0.08)),
      ];
    });
    hand.line(random() < 0.5 ? path : path.reverse(), 0.005, 1.35, accent && layer === 0);
    level += size * between(random, 0.16, 0.42);
  }
};

/** Strands leaving one place and spreading: a current, a field, a fall of cloth. */
const strands: Motif = (hand, { x, y, size, accent }) => {
  const { random } = hand;
  const count = Math.round(between(random, 3, 7));
  const way = random() * 6.3;
  const bend = between(random, 0.35, 1.1) * (random() < 0.5 ? -1 : 1);
  const long = size * between(random, 1.4, 2.3);
  for (let i = 0; i < count; i += 1) {
    const across = (i - (count - 1) / 2) * size * between(random, 0.05, 0.12);
    const fan = 1 + i * 0.09;
    const start: Vec = [
      x - (Math.cos(way) * long) / 2 - Math.sin(way) * across,
      y - (Math.sin(way) * long) / 2 + Math.cos(way) * across,
    ];
    const reach = long * between(random, 0.7, 1.05);
    const path = [0, 0.3, 0.62, 1].map((t): Vec => {
      const turn = way + bend * t * fan;
      return [
        start[0] + Math.cos(turn) * reach * t - Math.sin(way) * across * t * 2.2,
        start[1] + Math.sin(turn) * reach * t + Math.cos(way) * across * t * 2.2,
      ];
    });
    hand.line(random() < 0.75 ? path : path.reverse(), 0.0046, 1.5, accent && i === 1);
  }
};

/** An upright with a few limbs, each leaving at its own height. */
const stem: Motif = (hand, { x, y, size, accent }) => {
  const { random } = hand;
  const foot: Vec = [x + around(random, 0, 0.05), y + size * between(random, 0.8, 1.1)];
  const sway = around(random, 0, 0.3) * size;
  const at = (t: number): Vec => [
    foot[0] + sway * t * t + Math.sin(t * 3) * size * 0.05,
    foot[1] - size * 1.9 * t,
  ];
  const height = between(random, 0.75, 1);
  hand.line(
    [0, 0.3, 0.6, 1].map((t) => at(t * height)),
    0.0064,
    1.2,
    accent,
  );
  if (random() < 0.6)
    hand.line(
      [0.04, 0.35, 0.7].map((t) => mix(at(t), [at(t)[0] + size * 0.09, at(t)[1]], 1 - t)),
      0.0044,
      1.4,
    );
  let side = random() < 0.5 ? -1 : 1;
  const limbs = Math.round(between(random, 1.6, 5.4));
  for (let i = 0; i < limbs; i += 1) {
    const root = at(height * between(random, 0.3, 0.92));
    const long = size * between(random, 0.25, 0.85);
    const rise = between(random, -0.2, 1.1);
    hand.line(
      [
        root,
        [root[0] + side * long * 0.45, root[1] - long * rise * 0.28],
        [root[0] + side * long, root[1] - long * rise],
      ],
      0.0044,
      1.6,
    );
    if (random() < 0.7) side = -side;
  }
};

/** Broken arcs around a shared centre: a vault, a ripple, a wheel seen in passing. */
const arcs: Motif = (hand, { x, y, size, accent }) => {
  const { random } = hand;
  const count = Math.round(between(random, 2, 4.6));
  const facing = random() * 6.3;
  const flat = between(random, 0.35, 1);
  let radius = size * between(random, 0.35, 0.6);
  for (let i = 0; i < count; i += 1) {
    const sweep = between(random, 1.1, 3.9);
    const from = facing - sweep / 2 + around(random, 0, 0.5);
    const path = Array.from({ length: 7 }, (_, step): Vec => {
      const angle = from + (sweep * step) / 6;
      return [x + Math.cos(angle) * radius, y + Math.sin(angle) * radius * flat];
    });
    hand.line(random() < 0.5 ? path : path.reverse(), 0.005, 1.7, accent && i === count - 1);
    radius += size * between(random, 0.12, 0.34);
  }
};

export const MOTIFS: readonly Motif[] = [round, block, ridge, strands, stem, arcs];
