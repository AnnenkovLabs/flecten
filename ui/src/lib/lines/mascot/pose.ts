import type { LinesLineState } from "../../../../../shared/lines";

export type MascotActivity = LinesLineState["activity"];

/** What the rig shows at one moment. Angles in radians, positions in body units (the body is about 2 wide). */
export interface Pose {
  yaw: number;
  pitch: number;
  roll: number;
  x: number;
  y: number;
  /** 1 rest, below 1 squashed, above 1 stretched. */
  squash: number;
  lookX: number;
  lookY: number;
  /** 0 open, 1 shut. */
  lid: number;
  /** 0 awake, 1 asleep with eyes as two short curves. */
  sleep: number;
  eyes: number;
}

export type PoseKey = keyof Pose;
export const poseKeys: readonly PoseKey[] = [
  "yaw",
  "pitch",
  "roll",
  "x",
  "y",
  "squash",
  "lookX",
  "lookY",
  "lid",
  "sleep",
  "eyes",
];

export interface PoseInput {
  activity: MascotActivity;
  paused: boolean;
  /** Per mascot, so none blinks or glances in unison. */
  seed: number;
  /** Seconds. */
  time: number;
  /** Large enough to breathe and hop; the small ones stay still between events. */
  lively: boolean;
  /** No motion at all: the still pose of the state. */
  still: boolean;
  /** Where the pointer is, -1..1 each way, or null when it is far away. */
  look: { x: number; y: number } | null;
  /** A click: when it happened and which way to turn (-1 or 1). */
  hop: { at: number; dir: number } | null;
}

const bump = (x: number, centre: number, width: number): number =>
  Math.exp(-(((x - centre) / width) ** 2));
const unit = (seed: number, salt: number, index: number): number => {
  const v = Math.sin(seed * 12.9898 + salt * 78.233 + index * 37.719) * 43758.5453;
  return v - Math.floor(v);
};
const BLINK = { salt: 1, period: 3.6, length: 0.22 };
const GLANCE = { salt: 2, period: 9, length: 1.5 };
const HOP = { salt: 3, period: 7.5, length: 0.8 };
type Event = typeof BLINK;

function startOf(seed: number, event: Event, index: number): number {
  return index * event.period + event.period * (0.18 + 0.62 * unit(seed, event.salt, index));
}
/** Seconds since the latest start of a recurring event. */
function ageOf(seed: number, event: Event, time: number): number {
  const index = Math.floor(time / event.period);
  const start = startOf(seed, event, index);
  return time >= start ? time - start : time - startOf(seed, event, index - 1);
}
function nextStart(seed: number, event: Event, time: number): number {
  const index = Math.floor(time / event.period);
  const start = startOf(seed, event, index);
  return start > time ? start : startOf(seed, event, index + 1);
}
const sideOf = (seed: number, event: Event, time: number): number =>
  unit(seed, event.salt + 10, Math.floor((time - ageOf(seed, event, time)) / event.period + 0.5)) <
  0.5
    ? -1
    : 1;

export const REST: Pose = {
  yaw: 0,
  pitch: 0,
  roll: 0,
  x: 0,
  y: 0,
  squash: 1,
  lookX: 0,
  lookY: 0,
  lid: 0,
  sleep: 0,
  eyes: 1,
};

/** Where the pose is heading right now. Pure: the same input always gives the same pose. */
export function targetPose(input: PoseInput): Pose {
  const { activity, paused, seed, lively, still } = input;
  const time = still ? 0 : input.time;
  const live = still ? 0 : 1;
  const p: Pose = { ...REST, yaw: (unit(seed, 0, 0) - 0.5) * 0.36 };
  const breath = Math.sin(time * 1.6 + seed * 6) * (lively ? live : 0);
  const blink = still ? Infinity : ageOf(seed, BLINK, time);
  p.lid = blink < BLINK.length ? Math.sin((blink / BLINK.length) * Math.PI) : 0;

  if (paused) {
    Object.assign(p, {
      sleep: 1,
      lid: 1,
      pitch: 0.16,
      roll: 0.1,
      yaw: p.yaw * 0.5,
      squash: 0.97 + 0.02 * breath,
      y: -0.03 + 0.012 * breath,
    });
  } else if (activity === "thinking") {
    const sway = Math.sin(time * 1.1 + seed * 5) * live;
    Object.assign(p, {
      roll: 0.17 + 0.05 * sway,
      yaw: 0.22 + 0.08 * Math.sin(time * 0.8 + seed) * live,
      pitch: -0.06,
      lookX: 0.8,
      lookY: 0.8,
      squash: 1 + 0.01 * breath,
    });
  } else if (activity === "working") {
    const u = (time * 2.4 + seed) % 1;
    const air = 4 * u * (1 - u);
    Object.assign(p, {
      y: still ? 0 : 0.17 * air,
      squash: still ? 1 : 0.9 + 0.17 * air,
      yaw: 0.1 * Math.sin(time * 1.3 + seed) * live + p.yaw * 0.5,
      lookX: 0.5 * Math.sin(time * 1.7 + seed) * live,
      lookY: -0.1,
      eyes: 0.92,
      lid: Math.max(p.lid, 0.18),
    });
  } else if (activity === "waiting") {
    Object.assign(p, { yaw: 0, pitch: 0.11, lookX: 0, lookY: 0, squash: 1 + 0.01 * breath });
    const age = still || !lively ? Infinity : ageOf(seed, HOP, time);
    if (age < HOP.length) {
      const u = age / HOP.length;
      p.y += 0.36 * 4 * u * (1 - u);
      p.squash +=
        -0.1 * bump(u, 0.06, 0.07) + 0.07 * bump(u, 0.45, 0.2) - 0.08 * bump(u, 0.94, 0.06);
    }
  } else if (activity === "blocked") {
    Object.assign(p, {
      pitch: 0.2,
      roll: -0.07,
      yaw: p.yaw * 0.4,
      y: -0.05,
      squash: 0.94 + 0.008 * breath,
      lookX: 0,
      lookY: -0.9,
      eyes: 0.9,
      lid: Math.max(p.lid * 0.5, 0.3),
    });
  } else {
    const age = still ? Infinity : ageOf(seed, GLANCE, time);
    if (age < GLANCE.length) {
      const u = age / GLANCE.length,
        side = sideOf(seed, GLANCE, time),
        k = bump(u, 0.5, 0.28);
      p.yaw += side * 0.38 * k;
      p.lookX = side * k;
      p.lookY = 0.1 * k;
    }
    p.squash = 1 + 0.014 * breath;
    p.y = 0.012 * breath;
  }

  if (input.look && !paused && !still) {
    p.lookX = input.look.x;
    p.lookY = input.look.y;
    p.yaw += input.look.x * 0.3;
    p.pitch += input.look.y * -0.12;
  }
  if (input.hop && !still) {
    const age = time - input.hop.at;
    if (age >= 0 && age < HOP.length) {
      const u = age / HOP.length;
      p.y += 0.42 * 4 * u * (1 - u);
      p.yaw += input.hop.dir * 0.8 * Math.sin(Math.PI * u);
      p.squash +=
        -0.12 * bump(u, 0.06, 0.07) + 0.08 * bump(u, 0.45, 0.2) - 0.1 * bump(u, 0.94, 0.06);
      p.sleep = 0;
      p.lid = Math.min(p.lid, 0.1);
    }
  }
  return p;
}

/** Whether the target keeps changing by itself (breathing, bouncing, sway) rather than only in short events. */
export function isContinuous(
  input: Pick<PoseInput, "activity" | "paused" | "lively" | "still">,
): boolean {
  if (input.still) return false;
  if (!input.paused && (input.activity === "working" || input.activity === "thinking")) return true;
  return input.lively;
}

/** Whether the motion needs full frame rate: bouncing, sway, a hop or following the pointer. Slow breathing and blinks do not. */
export function isBrisk(
  input: Pick<
    PoseInput,
    "activity" | "paused" | "time" | "look" | "hop" | "seed" | "lively" | "still"
  >,
): boolean {
  if (input.still) return false;
  if (input.look || (input.hop && input.time - input.hop.at < HOP.length)) return true;
  if (input.paused) return false;
  if (input.activity === "working" || input.activity === "thinking") return true;
  return (
    input.activity === "waiting" && input.lively && ageOf(input.seed, HOP, input.time) < HOP.length
  );
}

/** The next time the target starts moving on its own, in seconds. Infinity when nothing is scheduled. */
export function nextWake(
  input: Pick<PoseInput, "activity" | "paused" | "seed" | "time" | "lively" | "still">,
): number {
  if (input.still || input.paused) return Number.POSITIVE_INFINITY;
  const { seed, time } = input;
  let next = nextStart(seed, BLINK, time);
  if (input.activity === "idle") next = Math.min(next, nextStart(seed, GLANCE, time));
  if (input.activity === "waiting" && input.lively)
    next = Math.min(next, nextStart(seed, HOP, time));
  return next;
}

const OMEGA: Record<PoseKey, number> = {
  yaw: 9,
  pitch: 9,
  roll: 9,
  x: 12,
  y: 20,
  squash: 22,
  lookX: 14,
  lookY: 14,
  lid: 40,
  sleep: 8,
  eyes: 10,
};

/** Critically damped spring of every channel towards the target; returns the largest remaining distance. */
export function stepPose(pose: Pose, velocity: Pose, target: Pose, dt: number): number {
  let left = 0;
  for (const key of poseKeys) {
    const w = OMEGA[key],
      x = pose[key] - target[key],
      v = velocity[key];
    const e = Math.exp(-w * dt),
      tmp = (v + w * x) * dt;
    pose[key] = target[key] + (x + tmp) * e;
    velocity[key] = (v - w * tmp) * e;
    left = Math.max(left, Math.abs(pose[key] - target[key]) + Math.abs(velocity[key]) * 0.05);
  }
  return left;
}
