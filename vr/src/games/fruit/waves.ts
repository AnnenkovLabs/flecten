// What flies and when: throws on the beat at a pace that climbs by thirds of the round, a breath and then
// the biggest burst on the first beat of every peak part.
import { seeded } from "../random";
import { PHRASE, type Section } from "../songs";
import { BANANA_KIND, type Power, SPECIAL, WATERMELON } from "./kinds";

export interface Throw {
  /** Song seconds at the top of its arc, the moment to cut it. */
  at: number;
  /** Degrees right of straight ahead. */
  bearing: number;
  /** 0 at the belly, 1 just over the eyes. */
  height: number;
  kind: number;
  bomb: boolean;
  /** Things with the same number above 0 top out in one line, for one sweep. */
  fan: number;
  hand: 0 | 1;
  /** The way of the stroke: 0 down, PI up, PI / 2 to the right. */
  angle: number;
}

/** A slow pace for the extra throws: over a fast song every second beat counts. */
export const walk = (tempo: number): number => (tempo < 0.42 ? tempo * 2 : tempo);

/** s a single, p a pair for both hands, x two arcs crossing, a number a fan of so many. */
type Shape = "s" | "p" | "x" | 3 | 4 | 5 | 6 | 7;
interface Act {
  /** Fruit a second. */
  rate: number;
  /** At most this many top out within three seconds. */
  most: number;
  /** Half of the biggest burst: one fan for each hand. */
  burst: number;
  shapes: ReadonlyArray<readonly [Shape, number]>;
}
/** The round in thirds. */
const ACTS: readonly Act[] = [
  {
    rate: 2.2,
    most: 11,
    burst: 3,
    shapes: [
      ["s", 45],
      ["p", 20],
      [3, 25],
      [4, 10],
    ],
  },
  {
    rate: 3.4,
    most: 14,
    burst: 4,
    shapes: [
      ["s", 30],
      ["p", 25],
      ["x", 10],
      [4, 20],
      [5, 15],
    ],
  },
  {
    rate: 5.4,
    most: 18,
    burst: 5,
    shapes: [
      ["s", 28],
      ["p", 36],
      ["x", 14],
      [5, 10],
      [6, 7],
      [7, 5],
    ],
  },
];
/** Nothing tops out this long before a burst. */
const BREATH = 0.75;
/** Metres from the person at which the tops are thrown, near enough for drawing the line. */
const AWAY = 1.1;
const HIGH = 0.7;
/** How often each fruit comes, by its place in `KINDS`. */
const OFTEN = [9, 5, 5, 11, 7, 6, 8, 7, 7, 7, 7, 5, 6] as const;
/** The ones small enough to fly side by side. */
const SMALL = [3, 4, 5, 6, 7, 8, 9, 10, 11] as const;
/** When the three bananas come, as shares of the round. */
const BANANAS: ReadonlyArray<readonly [number, Power]> = [
  [0.18, "ice"],
  [0.44, "frenzy"],
  [0.68, "double"],
];

export function compose(
  sections: readonly Section[],
  beat: number,
  round: number,
  /** Nothing tops out after this song second. */
  until: number,
): Throw[] {
  const random = seeded(round * 977 + 5);
  const out: Throw[] = [];
  const snap = (at: number): number => Math.round((at * 2) / beat) * (beat / 2);
  let fans = 0;
  let side = 1;
  let throws = 0;
  let bananas = 0;
  let last = 0;

  const fruit = (from?: readonly number[]): number => {
    const pool = from ?? OFTEN.map((_, i) => i);
    for (let tries = 0; ; tries++) {
      let luck = random() * pool.reduce((sum, i) => sum + OFTEN[i]!, 0);
      const found =
        pool.find((i) => {
          luck -= OFTEN[i]!;
          return luck < 0;
        }) ?? pool[0]!;
      if (found === last && tries <= 3) continue;
      last = found;
      return found;
    }
  };

  const add = (at: number, bearing: number, height: number, more: Partial<Throw> = {}): void => {
    const hand = more.hand ?? (bearing < 0 ? 0 : 1);
    out.push({
      at,
      bearing,
      height,
      kind: fruit(),
      bomb: false,
      fan: 0,
      angle: random() < 0.75 ? (hand === 0 ? 0.7 : -0.7) : Math.PI + (hand === 0 ? -0.7 : 0.7),
      ...more,
      hand,
    });
  };

  const single = (at: number): void => {
    side = -side;
    const next = BANANAS[bananas];
    if (next && at / until >= next[0]) {
      bananas++;
      add(at, side * 22, 0.6, { kind: SPECIAL[next[1]] });
      return;
    }
    // One in eight from the middle of the round on, and only where no sweep is meant to pass.
    const bomb = at / until > 0.4 && throws >= 7;
    if (bomb) throws = -1;
    add(at, side * (bomb ? 24 + random() * 20 : 12 + random() * 34), 0.1 + random() * 0.85, {
      bomb,
    });
  };

  /** `count` in one straight line on one side, level or slanting, for one sweep of one hand. */
  const fan = (at: number, count: number, hand: 0 | 1): void => {
    fans++;
    const way = hand === 0 ? 1 : -1;
    const span = Math.min(56, 11.5 * (count - 1));
    const centre = -way * (Math.max(6, span / 2 - 6) + random() * 10);
    const slope = [0, 0.55, -0.55, 0.3, -0.3][Math.floor(random() * 5)]!;
    const middle = 0.5 + (random() - 0.5) * 0.25;
    const wide = 2 * AWAY * Math.sin((span * Math.PI) / 360);
    const angle = Math.atan2(way * wide, -way * slope * HIGH);
    // Now and then all of one sort, like a basket tipped out.
    const same = random() < 0.3 ? fruit(SMALL) : undefined;
    for (let i = 0; i < count; i++) {
      const k = i / (count - 1) - 0.5;
      add(at + i * 0.012, centre + way * span * k, middle + way * slope * k, {
        fan: fans,
        hand,
        angle,
        kind: same ?? fruit(count > 3 ? SMALL : undefined),
      });
    }
  };

  /** How many it threw. */
  const figure = (at: number, shape: Shape): number => {
    if (at > until * 0.4) throws++;
    if (shape === "s") {
      single(at);
      return 1;
    }
    if (shape === "p") {
      const bearing = 18 + random() * 22;
      const height = 0.25 + random() * 0.55;
      add(at, -bearing, height, { hand: 0 });
      add(at, bearing, height, { hand: 1 });
      return 2;
    }
    if (shape === "x") {
      // Two that cross in front of the chest, one high, one low.
      add(at, 9, 0.75, { hand: 0, angle: 0.8 });
      add(at, -9, 0.3, { hand: 1, angle: -0.8 });
      return 2;
    }
    side = -side;
    fan(at, shape, side < 0 ? 0 : 1);
    return shape;
  };

  const actAt = (at: number): Act => ACTS[Math.min(2, Math.floor((3 * at) / until))]!;
  const within = (at: number): number =>
    out.reduce((sum, other) => sum + (other.at > at - 3 ? 1 : 0), 0);
  const bursts = sections
    .map((section, i) => (section === "peak" ? i * PHRASE * beat : -1))
    .filter((at) => at > 4 && at < until);

  let time = snap(1.6);
  let nextBurst = 0;
  while (time <= until) {
    const act = actAt(time);
    const burst = bursts[nextBurst];
    if (burst !== undefined && time > burst - BREATH) {
      // The breath is not left longer than it should be.
      if (burst - (out.at(-1)?.at ?? 0) > 1.05) single(snap(burst - BREATH));
      const half = actAt(burst).burst;
      fan(burst, half, 0);
      fan(burst, half, 1);
      nextBurst++;
      time = snap(burst + Math.min(1.5, (half * 1.5) / actAt(burst).rate));
      continue;
    }
    const total = act.shapes.reduce((sum, [, share]) => sum + share, 0);
    let luck = random() * total;
    let shape = act.shapes.find(([, share]) => {
      luck -= share;
      return luck < 0;
    })![0];
    // Room is kept in the window for the burst that is coming.
    const kept = burst !== undefined && burst - time < 3 ? 2 * actAt(burst).burst : 0;
    const room = act.most - kept - within(time);
    if (typeof shape === "number" && shape > room) shape = room >= 3 ? (room as Shape) : "s";
    const threw = room > 0 || time - (out.at(-1)?.at ?? 0) > 1.4 ? figure(time, shape) : 0;
    // On the half beat, and never so close that two groups read as one.
    time = Math.max(snap(time + beat / 2), snap(time + threw / act.rate));
  }
  return out.sort((a, b) => a.at - b.at);
}

/** One more thrown outside the composed waves: a frenzy pours them in, a hot streak adds its own. */
export function extra(at: number, side: number, random: () => number): Throw {
  const hand = side < 0 ? 0 : 1;
  const small = SMALL[Math.floor(random() * SMALL.length)]!;
  return {
    at,
    bearing: side * (16 + random() * 32),
    height: 0.15 + random() * 0.8,
    kind: random() < 0.2 ? BANANA_KIND : random() < 0.12 ? WATERMELON : small,
    bomb: false,
    fan: 0,
    hand,
    angle: hand === 0 ? 0.7 : -0.7,
  };
}
