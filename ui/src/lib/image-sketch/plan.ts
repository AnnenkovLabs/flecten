import { type Hand, MOTIFS, type Motif } from "./motifs";
import { around, between, type Random, randomFrom, type Vec } from "./random";

/** One point of the hand: position in units of the short side, nib width, time in the stroke. */
export interface SketchPoint {
  x: number;
  y: number;
  width: number;
  at: number;
}

export interface SketchStroke {
  points: SketchPoint[];
  start: number;
  duration: number;
  accent: boolean;
}

/** One attempt at the composition. The next attempt is drawn over the fading previous one. */
export interface SketchPass {
  strokes: SketchStroke[];
  duration: number;
}

const STEP = 0.012;

/** Passes through every control point, then resamples to even steps. */
function curve(controls: readonly Vec[]): Vec[] {
  const dense: Vec[] = [];
  for (let i = 0; i < controls.length - 1; i += 1) {
    const b = controls[i] as Vec;
    const c = controls[i + 1] as Vec;
    const a = controls[i - 1] ?? b;
    const d = controls[i + 2] ?? c;
    for (let step = 0; step < 28; step += 1) {
      const t = step / 28;
      const axis = (k: 0 | 1) =>
        0.5 *
        (2 * b[k] +
          (c[k] - a[k]) * t +
          (2 * a[k] - 5 * b[k] + 4 * c[k] - d[k]) * t * t +
          (3 * b[k] - a[k] - 3 * c[k] + d[k]) * t * t * t);
      dense.push([axis(0), axis(1)]);
    }
  }
  const last = controls.at(-1);
  if (last) dense.push(last);
  const even: Vec[] = dense[0] ? [dense[0]] : [];
  let previous = dense[0];
  let left = STEP;
  for (const point of dense.slice(1)) {
    if (!previous) break;
    let length = Math.hypot(point[0] - previous[0], point[1] - previous[1]);
    while (length >= left) {
      const ratio: number = left / length;
      previous = [
        previous[0] + (point[0] - previous[0]) * ratio,
        previous[1] + (point[1] - previous[1]) * ratio,
      ];
      even.push(previous);
      length -= left;
      left = STEP;
    }
    left -= length;
    previous = point;
  }
  return even;
}

/**
 * Hands slow down in bends (speed falls with the cube root of curvature) and press harder
 * when slow. Both come from the same speed, which is what makes a line look drawn.
 */
function inked(random: Random, path: readonly Vec[], nib: number, haste: number): SketchPoint[] {
  const phase = random() * 6.3;
  const tremor = between(random, 0.0008, 0.0022);
  const points: SketchPoint[] = [];
  let at = 0;
  for (let i = 0; i < path.length; i += 1) {
    const here = path[i] as Vec;
    const before = path[Math.max(0, i - 2)] as Vec;
    const after = path[Math.min(path.length - 1, i + 2)] as Vec;
    const bend =
      Math.hypot(before[0] + after[0] - 2 * here[0], before[1] + after[1] - 2 * here[1]) /
      (4 * STEP * STEP);
    const along = i / Math.max(1, path.length - 1);
    const ends = Math.min(1, 0.32 + 3.4 * Math.min(along, 1 - along));
    const speed = haste * ends * Math.min(1, (3 / (0.6 + bend)) ** (1 / 3));
    at += (STEP / speed) * 1000;
    const drift = i * 0.09 + phase;
    const press = 1.25 - 0.42 * (speed / haste);
    const taper = Math.min(1, along * 9 + 0.28) * Math.min(1, (1 - along) * 5 + 0.12);
    points.push({
      x: here[0] + (Math.sin(drift) + Math.sin(drift * 2.7)) * tremor,
      y: here[1] + (Math.cos(drift * 1.3) + Math.sin(drift * 3.1)) * tremor,
      width: nib * press * taper * (0.92 + 0.08 * Math.sin(drift * 0.7)),
      at,
    });
  }
  return points;
}

/** Endless compositions for one image: same seed, same drawing; no attempt repeats another. */
export function createSketch(seed: string, aspect: number): () => SketchPass {
  const random = randomFrom(seed);
  const wide = Math.max(1, aspect);
  const tall = Math.max(1, 1 / aspect);
  const light = random() * Math.PI * 2;
  let lead: Motif | undefined;

  return () => {
    const strokes: SketchStroke[] = [];
    let clock = between(random, 120, 380);
    const hand: Hand = {
      random,
      wide,
      tall,
      light,
      rest(from, to) {
        clock += between(random, from, to);
      },
      line(path, nib, haste, accent = false) {
        const points = inked(random, curve(path), nib, haste * between(random, 0.85, 1.2));
        const duration = points.at(-1)?.at ?? 0;
        if (points.length < 3) return;
        strokes.push({ points, start: clock, duration, accent });
        clock += duration + between(random, 40, 170);
      },
    };
    const order = MOTIFS.map((motif) => ({ motif, rank: motif === lead ? 2 : random() }))
      .sort((a, b) => a.rank - b.rank)
      .map(({ motif }) => motif);
    lead = order[0];
    // The subject sits near a third of the frame and the rest answers it from the other side.
    const side = random() < 0.5 ? -1 : 1;
    const rise = around(random, 0, 0.16);
    const count = random() < 0.45 ? 2 : 3;
    const accent = Math.floor(random() * count);
    for (const [index, motif] of order.slice(0, count).entries()) {
      const away =
        index === 0 ? side * between(random, 0.08, 0.2) : -side * between(random, 0.12, 0.33);
      motif(hand, {
        x: wide * (0.5 + away),
        y: tall * (0.52 + (index === 0 ? rise : -rise + around(random, 0, 0.2))),
        size: index === 0 ? between(random, 0.24, 0.38) : between(random, 0.11, 0.22),
        accent: index === accent,
      });
      hand.rest(260, 900);
    }
    return { strokes, duration: clock + between(random, 700, 1500) };
  };
}
