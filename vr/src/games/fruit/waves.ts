// What flies and when: throws on the beat at a pace that climbs by thirds of the round, a breath and then
// the biggest burst on the first beat of every peak part.
import { seeded } from "../random";
import { PHRASE, type Section } from "../songs";
import { aside, comesFrom, meet, SPAN, WIDEST } from "./field";
import { BANANA_KIND, type Power, SPECIAL, WATERMELON } from "./kinds";

export interface Throw {
  /** Song seconds at the top of its arc, the moment to cut it. */
  at: number;
  /** Degrees right of straight ahead. */
  bearing: number;
  /** The same where it comes up. */
  from: number;
  /** 0 at the hip, 1 a hand above the head. */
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
type Shape = "s" | "p" | "x" | 3 | 4;
interface Act {
  /** Fruit a second. */
  rate: number;
  /** At most this many top out within three seconds. */
  most: number;
  /** Half of the biggest burst: one fan for each hand. */
  burst: number;
  shapes: ReadonlyArray<readonly [Shape, number]>;
}
/** The round in thirds: few, big and slow enough to read. */
const ACTS: readonly Act[] = [
  {
    rate: 1.2,
    most: 6,
    burst: 2,
    shapes: [
      ["s", 35],
      ["p", 25],
      [3, 40],
    ],
  },
  {
    rate: 1.8,
    most: 8,
    burst: 3,
    shapes: [
      ["s", 24],
      ["p", 26],
      ["x", 8],
      [3, 30],
      [4, 12],
    ],
  },
  {
    rate: 2.6,
    most: 11,
    burst: 3,
    shapes: [
      ["s", 22],
      ["p", 30],
      ["x", 8],
      [3, 20],
      [4, 20],
    ],
  },
];
/** Nothing tops out this long before a burst. */
const BREATH = 0.75;
/** Metres out at which the tops are thrown, near enough for drawing the line of a fan. */
const AWAY = meet(0.62);
/** Two groups topping out this close in seconds keep this many degrees apart for the eye. */
const APART = 0.7;
const CLEAR = 19;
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
  let turn = 1;
  let high = false;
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

  const thrown = (
    at: number,
    bearing: number,
    height: number,
    more: Partial<Throw> = {},
  ): Throw => {
    const hand = more.hand ?? (bearing < 0 ? 0 : 1);
    return {
      at,
      bearing,
      from: comesFrom(random, bearing),
      height,
      kind: fruit(),
      bomb: false,
      fan: 0,
      angle: random() < 0.75 ? (hand === 0 ? 0.7 : -0.7) : Math.PI + (hand === 0 ? -0.7 : 0.7),
      ...more,
      hand,
    };
  };

  /** High over the shoulders or low by the hips: the arm has somewhere to go. */
  const height = (up = random() < 0.8): number => (up ? 0.75 + random() * 0.25 : random() * 0.2);

  /** The height as it is seen: near straight ahead a high top is held under the chin. */
  const seen = (one: Throw): number =>
    Math.abs(one.bearing) < 20 ? Math.min(one.height, 0.38) : one.height;

  /** Takes the first of a few tries that covers nothing already in the air. */
  const place = (make: () => Throw[]): number => {
    for (let tries = 0; tries < 8; tries++) {
      const group = make();
      const free = group.every((one) =>
        out.every(
          (other) =>
            Math.abs(one.at - other.at) > APART ||
            Math.hypot(one.bearing - other.bearing, (seen(one) - seen(other)) * 50) > CLEAR,
        ),
      );
      if (!free) continue;
      out.push(...group);
      return group.length;
    }
    return 0;
  };

  /** By turns left and right, high and low, so that the arm has to travel between them. */
  const single = (at: number): number => {
    const way = -turn;
    const [share, banana] = BANANAS[bananas] ?? [Infinity];
    const power = at / until >= share ? banana : undefined;
    // One in eight from the middle of the round on, and only where no sweep is meant to pass.
    const bomb = !power && at / until > 0.4 && throws >= 7;
    const threw = place(() => {
      const up = height(!high);
      const more = power ? { kind: SPECIAL[power] } : { bomb };
      return [thrown(at, way * aside(random, up), up, more)];
    });
    if (!threw) return 0;
    turn = way;
    high = !high;
    if (power) bananas++;
    if (bomb) throws = -1;
    return threw;
  };

  /**
   * `count` in one straight line, for one long sweep of one hand: from low in front up and out to its
   * side. Alone it starts across the body; in a burst each hand keeps to its own side.
   */
  const fan = (at: number, count: number, hand: 0 | 1, own: boolean): Throw[] => {
    fans++;
    const way = hand === 0 ? -1 : 1;
    const inner = own ? 14 : 4 - WIDEST;
    const outer = WIDEST - random() * 2;
    const low = random() * 0.06;
    const rise = 0.86 + random() * 0.08;
    const wide = (AWAY * (outer - inner) * Math.PI) / 180;
    // Mostly down and in, now and then back up the same line.
    const angle = Math.atan2(-way * wide, rise * SPAN) + (random() < 0.7 ? 0 : Math.PI);
    // Now and then all of one sort, like a basket tipped out.
    const same = random() < 0.3 ? fruit(SMALL) : undefined;
    return Array.from({ length: count }, (_, i) => {
      const k = i / (count - 1);
      const bearing = way * (outer + (inner - outer) * k);
      return thrown(at + i * 0.012, bearing, low + rise * (1 - k), {
        // Up along the whole front, closing into the line.
        from: bearing * 1.25,
        fan: fans,
        hand,
        angle,
        kind: same ?? fruit(own || count > 3 ? SMALL : undefined),
      });
    });
  };

  /** How many it threw, none when there was no free place. */
  const figure = (at: number, shape: Shape): number => {
    if (at > until * 0.4) throws++;
    if (shape === "s") return single(at);
    if (shape === "p")
      return place(() => {
        const up = height();
        // Far enough apart that the two of the biggest do not touch.
        const bearing = aside(random, up, 16);
        const from = comesFrom(random, bearing);
        return [
          thrown(at, -bearing, up, { hand: 0, from: -from }),
          thrown(at, bearing, up, { hand: 1, from }),
        ];
      });
    if (shape === "x")
      // Two that cross in front of the body, one under the chin, one by the hips.
      return place(() => [
        thrown(at, 14, 0.36, { hand: 0, angle: 0.8, from: -40 }),
        thrown(at, -14, 0.02, { hand: 1, angle: -0.8, from: 40 }),
      ]);
    side = -side;
    return place(() => fan(at, shape, side < 0 ? 0 : 1, false));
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
      const half = actAt(burst).burst;
      // The breath is not left longer than it should be.
      const spare = actAt(burst).most - 2 * half - within(burst - BREATH);
      if (spare > 0 && burst - (out.at(-1)?.at ?? 0) > 1.05) single(snap(burst - BREATH));
      out.push(...fan(burst, half, 0, true), ...fan(burst, half, 1, true));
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
    if (typeof shape === "number" ? shape > room : shape !== "s" && room < 2) shape = "s";
    const threw = room > 0 ? figure(time, shape) : 0;
    // On the half beat, and never so close that two groups read as one.
    time = Math.max(snap(time + beat / 2), snap(time + threw / act.rate));
  }
  return out.sort((a, b) => a.at - b.at);
}

/** One more thrown outside the composed waves: a frenzy pours them in, a hot streak adds its own. */
export function extra(at: number, side: number, random: () => number): Throw {
  const hand = side < 0 ? 0 : 1;
  const small = SMALL[Math.floor(random() * SMALL.length)]!;
  const height = random() < 0.8 ? 0.75 + random() * 0.25 : random() * 0.2;
  const bearing = side * aside(random, height);
  return {
    at,
    bearing,
    from: comesFrom(random, bearing),
    height,
    kind: random() < 0.2 ? BANANA_KIND : random() < 0.12 ? WATERMELON : small,
    bomb: false,
    fan: 0,
    hand,
    angle: hand === 0 ? 0.7 : -0.7,
  };
}
