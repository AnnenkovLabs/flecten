import { seeded } from "../games/random";

/** Sizes of the whip in metres. Leaders are solved; the visible tails echo them. */
export const HANDLE = 0.17;
export const NECK = 0.12;
export const LEADERS = 8;
export const TAILS = 90;
export const TAIL_POINTS = 13;
export const SEGMENTS = TAIL_POINTS - 1;
export const NECK_POINTS = 5;
export const LOOP_POINTS = 10;
export const LOOP = 0.19;
/** The latest a tail's tip runs behind its leaders, seconds. */
export const MAX_DELAY = 0.06;

/** What the solver needs to know of a strap. */
export interface Strap {
  length: number;
  /** Where on the neck's end it is bound, and how far it leans out from the axis. */
  angle: number;
  splay: number;
  drag: number;
  stiff: number;
}

export interface Tail extends Strap {
  /** Half width and half thickness of the suede. */
  width: number;
  thick: number;
  tone: number;
  /** Turn of the strap from root to tip, radians. */
  twist: number;
  /** The leaders it follows and how much each. */
  leaders: readonly number[];
  weights: readonly number[];
  delay: number;
  /** A wave of its own along the strap: how strong, how many radians per segment, where it starts. */
  curl: number;
  wave: number;
  phase: number;
  /** How much more (or less) than its leaders its end hangs. */
  flop: number;
}

/** Cognac and burgundy suede. */
const TONES = [0x7e4420, 0x6a1f1e, 0x8c5228, 0x581a1c, 0x713419, 0x762824, 0x683016, 0x62201c];

export const leaderStraps = (count = LEADERS): Strap[] =>
  Array.from({ length: count }, (_, i) => ({
    length: 0.44,
    angle: (i / count) * Math.PI * 2,
    splay: 0.14 + (i % 3) * 0.14,
    drag: 0.1 + ((i * 5) % count) * 0.04,
    stiff: 0.5 + ((i * 3) % count) * 0.18,
  }));

export function tailSpecs(count = TAILS): Tail[] {
  const random = seeded(7);
  const between = (from: number, to: number): number => from + (to - from) * random();
  return Array.from({ length: count }, (_, i) => {
    // Golden angle, so neighbours in the list sit apart on the binding.
    const angle = (i * 2.39996) % (Math.PI * 2);
    const slot = (angle / (Math.PI * 2)) * LEADERS;
    // Mostly one leader, a neighbour and a far one a little: an average of many would move as one.
    const near = Math.round(slot);
    const second = between(0, 0.42);
    return {
      length: between(0.4, 0.465),
      width: count > 40 ? between(0.0038, 0.0055) : between(0.0052, 0.0072),
      thick: between(0.0009, 0.0014),
      // A few amber ones among the red-brown and wine.
      tone: i % 11 === 4 ? 0x946428 : TONES[Math.floor(random() * TONES.length)]!,
      angle,
      splay: between(0.05, 0.36),
      drag: between(0.16, 0.3),
      stiff: between(0.75, 1.25),
      twist: between(-2.4, 2.4),
      leaders: [near % LEADERS, (near + (i % 3 === 0 ? 3 : i % 2 ? 1 : LEADERS - 1)) % LEADERS],
      weights: [1 - second, second],
      delay: between(0, MAX_DELAY),
      curl: between(0.03, 0.14),
      wave: between(0.35, 0.95),
      phase: between(0, Math.PI * 2),
      flop: between(-0.06, 0.16),
    };
  });
}
