import { collide, createSeparator } from "./collide";
import { NECK_POINTS, type Strap } from "./specs";
import { FIRST_TAIL, LOOP_STRAND, NECK_STRAND, type Strands } from "./strands";
import type { World } from "./world";

/** The step the stiffness and damping numbers are written for. */
const UNIT = 1 / 216;
/** A longer frame runs in slow motion rather than in long steps. */
const LONGEST = 1 / 36;
const GRAVITY = -9.81;
/** No point may travel faster than this, so a tracking jump cannot blow it up. */
const FASTEST = 30;
/**
 * Share of the speed lost each `UNIT`: heavy suede hangs still in a hand that merely moves about (`CALM`,
 * gone at `BRISK` metres per second), and a real swing keeps nearly all of it.
 */
const CALM = 0.045;
const BRISK = 4.5;
const LEATHER = 0.003;

/** Where the handle is: butt, unit axis towards the collar and a unit side across it. */
export interface Pose {
  x: number;
  y: number;
  z: number;
  ax: number;
  ay: number;
  az: number;
  sx: number;
  sy: number;
  sz: number;
}
export const createPose = (): Pose => ({
  x: 0,
  y: 0,
  z: 0,
  ax: 0,
  ay: 0,
  az: -1,
  sx: 1,
  sy: 0,
  sz: 0,
});

export interface Sim {
  /** Lay everything out straight from the handle, at rest. */
  reset(pose: Pose): void;
  /** The strands were placed by hand with the handle at `pose`: carry on from there, at rest. */
  sync(pose: Pose): void;
  /**
   * Move the strands to now in `steps` substeps; `pose` is where the handle has got to.
   * `after` is called behind each substep with the seconds still left in the frame.
   */
  advance(
    dt: number,
    pose: Pose,
    world: World | undefined,
    steps: number,
    after?: (left: number) => void,
  ): void;
  /** The fastest any point went in the last substep, metres per second. */
  readonly speed: number;
}

/** `apart` is how close two straps may come before they push each other away. */
export function createSim(
  strands: Strands,
  straps: readonly Strap[],
  handle: number,
  apart = 0.012,
): Sim {
  const { at, old, rest, inverse, stiff, drag, start, length } = strands;
  const from = createPose();
  const now = createPose();
  const separate = createSeparator(strands, apart);
  let previous = UNIT;
  let fastest = 0;

  function set(i: number, x: number, y: number, z: number): void {
    const k = i * 3;
    old[k] = at[k]!;
    old[k + 1] = at[k + 1]!;
    old[k + 2] = at[k + 2]!;
    at[k] = x;
    at[k + 1] = y;
    at[k + 2] = z;
  }

  /** The points the handle holds: the first two of the neck and both ends of the wrist loop. */
  function pin(pose: Pose): void {
    const neck = start[NECK_STRAND]!;
    const tip = handle;
    for (let i = 0; i < 2; i++) {
      const d = tip + i * rest[neck + 1]!;
      set(neck + i, pose.x + pose.ax * d, pose.y + pose.ay * d, pose.z + pose.az * d);
    }
    const loop = start[LOOP_STRAND]!;
    const end = loop + length[LOOP_STRAND]! - 1;
    set(loop, pose.x + pose.sx * 0.008, pose.y + pose.sy * 0.008, pose.z + pose.sz * 0.008);
    set(end, pose.x - pose.sx * 0.008, pose.y - pose.sy * 0.008, pose.z - pose.sz * 0.008);
  }

  /** The tails are bound round the end of the neck and leave it along its direction. */
  function bind(): void {
    const last = (start[NECK_STRAND]! + NECK_POINTS - 1) * 3;
    let ax = at[last]! - at[last - 3]!;
    let ay = at[last + 1]! - at[last - 2]!;
    let az = at[last + 2]! - at[last - 1]!;
    const l = Math.hypot(ax, ay, az) || 1;
    ax /= l;
    ay /= l;
    az /= l;
    // Two directions across the neck, from the handle's side.
    let d = now.sx * ax + now.sy * ay + now.sz * az;
    let ux = now.sx - ax * d,
      uy = now.sy - ay * d,
      uz = now.sz - az * d;
    d = Math.hypot(ux, uy, uz) || 1;
    ux /= d;
    uy /= d;
    uz /= d;
    const vx = ay * uz - az * uy,
      vy = az * ux - ax * uz,
      vz = ax * uy - ay * ux;
    for (let t = 0; t < straps.length; t++) {
      const strap = straps[t]!;
      const root = start[FIRST_TAIL + t]!;
      const cos = Math.cos(strap.angle),
        sin = Math.sin(strap.angle);
      const rx = ux * cos + vx * sin,
        ry = uy * cos + vy * sin,
        rz = uz * cos + vz * sin;
      const x = at[last]! + rx * 0.008,
        y = at[last + 1]! + ry * 0.008,
        z = at[last + 2]! + rz * 0.008;
      set(root, x, y, z);
      // The first stretch of a strap is stiff: it points where the binding sends it.
      for (let i = 1; i <= 2; i++) {
        const p = root + i;
        const k = p * 3;
        const s = rest[p]! * i;
        const pull = (i === 1 ? 0.09 : 0.025) * strap.stiff;
        at[k] = at[k]! + (x + (ax + rx * strap.splay) * s - at[k]!) * pull;
        at[k + 1] = at[k + 1]! + (y + (ay + ry * strap.splay) * s - at[k + 1]!) * pull;
        at[k + 2] = at[k + 2]! + (z + (az + rz * strap.splay) * s - at[k + 2]!) * pull;
      }
    }
  }

  function integrate(h: number): void {
    const fall = GRAVITY * h * h;
    // Time corrected: the last step may have been longer or shorter than this one.
    const carry = h / previous;
    const brisk = 1 / (BRISK * h);
    const limit = FASTEST * h;
    fastest = 0;
    for (let i = 0; i < strands.points; i++) {
      if (inverse[i] === 0) continue;
      const k = i * 3;
      let dx = (at[k]! - old[k]!) * carry,
        dy = (at[k + 1]! - old[k + 1]!) * carry,
        dz = (at[k + 2]! - old[k + 2]!) * carry;
      const moved = Math.sqrt(dx * dx + dy * dy + dz * dz);
      // Quadratic air drag, a little inner friction of leather, and the speed limit.
      const slow = Math.max(0, 1 - moved * brisk);
      const friction = (LEATHER + CALM * slow * slow) * (h / UNIT);
      let keep = (1 - Math.min(0.9, friction)) / (1 + drag[i]! * moved);
      if (moved * keep > limit) keep = limit / moved;
      if (moved * keep > fastest) fastest = moved * keep;
      dx *= keep;
      dy *= keep;
      dz *= keep;
      old[k] = at[k]!;
      old[k + 1] = at[k + 1]!;
      old[k + 2] = at[k + 2]!;
      at[k] = at[k]! + dx;
      at[k + 1] = at[k + 1]! + dy + fall;
      at[k + 2] = at[k + 2]! + dz;
    }
    fastest /= h;
    previous = h;
  }

  /** Keeps `a` and `b` a distance apart, sharing the correction by inverse mass. */
  function link(a: number, b: number, distance: number, strength: number, onlyPush: boolean): void {
    const i = a * 3,
      j = b * 3;
    const dx = at[j]! - at[i]!,
      dy = at[j + 1]! - at[i + 1]!,
      dz = at[j + 2]! - at[i + 2]!;
    const l = Math.sqrt(dx * dx + dy * dy + dz * dz);
    if (l < 1e-9 || (onlyPush && l >= distance)) return;
    const wa = inverse[a]!,
      wb = inverse[b]!;
    const total = wa + wb;
    if (total === 0) return;
    const c = ((l - distance) / l) * (strength / total);
    at[i] = at[i]! + dx * c * wa;
    at[i + 1] = at[i + 1]! + dy * c * wa;
    at[i + 2] = at[i + 2]! + dz * c * wa;
    at[j] = at[j]! - dx * c * wb;
    at[j + 1] = at[j + 1]! - dy * c * wb;
    at[j + 2] = at[j + 2]! - dz * c * wb;
  }

  function constrain(h: number): void {
    const scale = h / UNIT;
    for (let s = 0; s < strands.count; s++) {
      const first = start[s]!,
        end = first + length[s]!;
      for (let i = first + 2; i < end; i++)
        link(
          i - 2,
          i,
          (rest[i - 1]! + rest[i]!) * 0.97,
          Math.min(0.9, stiff[i - 1]! * scale),
          true,
        );
      const passes = 2 + strands.boost[s]!;
      for (let pass = 0; pass < passes; pass++)
        for (let i = first + 1; i < end; i++) link(i - 1, i, rest[i]!, 1, false);
    }
  }

  /** Leather neither stretches nor crumples: from the root outwards, no link stays much longer or shorter. */
  function tether(): void {
    for (let s = 0; s < strands.count; s++) {
      if (s === LOOP_STRAND) continue;
      const first = start[s]!,
        end = first + length[s]!;
      for (let i = first + 1; i < end; i++) {
        if (inverse[i] === 0) continue;
        const k = i * 3;
        const dx = at[k]! - at[k - 3]!,
          dy = at[k + 1]! - at[k - 2]!,
          dz = at[k + 2]! - at[k - 1]!;
        const l = Math.sqrt(dx * dx + dy * dy + dz * dz);
        const most = rest[i]! * 1.02,
          least = rest[i]! * 0.95;
        if ((l <= most && l >= least) || l < 1e-9) continue;
        const c = (l - (l > most ? most : least)) / l;
        at[k] = at[k]! - dx * c;
        at[k + 1] = at[k + 1]! - dy * c;
        at[k + 2] = at[k + 2]! - dz * c;
        // Most of the correction is not turned into speed, so the tip does not jitter.
        old[k] = old[k]! - dx * c * 0.82;
        old[k + 1] = old[k + 1]! - dy * c * 0.82;
        old[k + 2] = old[k + 2]! - dz * c * 0.82;
      }
    }
  }

  function sync(pose: Pose): void {
    Object.assign(from, pose);
    Object.assign(now, pose);
    previous = UNIT;
    fastest = 0;
    strands.boost.fill(0);
  }

  function reset(pose: Pose): void {
    sync(pose);
    for (let s = 0; s < strands.count; s++) {
      for (let n = 0; n < length[s]!; n++) {
        const i = start[s]! + n;
        const d =
          s === NECK_STRAND
            ? handle + n * rest[i]!
            : handle + rest[start[NECK_STRAND]! + 1]! * (NECK_POINTS - 1) + n * rest[i]!;
        const k = i * 3;
        at[k] = pose.x + pose.ax * d;
        at[k + 1] = pose.y + pose.ay * d;
        at[k + 2] = pose.z + pose.az * d;
        old[k] = at[k]!;
        old[k + 1] = at[k + 1]!;
        old[k + 2] = at[k + 2]!;
      }
    }
    strands.touch.fill(0);
    pin(now);
    bind();
  }

  function advance(
    dt: number,
    pose: Pose,
    world: World | undefined,
    steps: number,
    after?: (left: number) => void,
  ): void {
    const span = Math.min(dt, LONGEST);
    if (span <= 0) return;
    const h = span / steps;
    // A jump of the hand (tracking found again) carries the strands along instead of whipping them.
    const jx = pose.x - from.x,
      jy = pose.y - from.y,
      jz = pose.z - from.z;
    if (jx * jx + jy * jy + jz * jz > 0.45 ** 2) {
      for (let k = 0; k < at.length; k += 3) {
        at[k] = at[k]! + jx;
        at[k + 1] = at[k + 1]! + jy;
        at[k + 2] = at[k + 2]! + jz;
        old[k] = old[k]! + jx;
        old[k + 1] = old[k + 1]! + jy;
        old[k + 2] = old[k + 2]! + jz;
      }
      Object.assign(from, pose);
    }
    for (let n = 1; n <= steps; n++) {
      const t = n / steps;
      now.x = from.x + (pose.x - from.x) * t;
      now.y = from.y + (pose.y - from.y) * t;
      now.z = from.z + (pose.z - from.z) * t;
      let ax = from.ax + (pose.ax - from.ax) * t,
        ay = from.ay + (pose.ay - from.ay) * t,
        az = from.az + (pose.az - from.az) * t;
      const l = Math.hypot(ax, ay, az) || 1;
      ax /= l;
      ay /= l;
      az /= l;
      now.ax = ax;
      now.ay = ay;
      now.az = az;
      now.sx = pose.sx;
      now.sy = pose.sy;
      now.sz = pose.sz;
      integrate(h);
      pin(now);
      bind();
      constrain(h);
      if (world) collide(strands, world, t, steps);
      // Last, so what a collision pulled long is short again.
      tether();
      after?.(span * (1 - t));
    }
    separate();
    // Pushing leaders apart pulls them long as well.
    tether();
    Object.assign(from, pose);
  }

  return {
    reset,
    sync,
    advance,
    get speed() {
      return fastest;
    },
  };
}
