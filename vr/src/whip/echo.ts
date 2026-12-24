import type { Pose } from "./sim";
import { NECK_POINTS, SEGMENTS, TAIL_POINTS, type Tail } from "./specs";
import { FIRST_TAIL, NECK_STRAND, type Strands } from "./strands";
import { createTouching } from "./touching";
import type { World } from "./world";

/** Echo tails: every visible tail replays its leaders' recent bending with its own delay. */

const SLOTS = 64;
/** Delays are looked up in bins this long. */
const BIN = 0.002;
/** How fast a tail that touched something goes back to the echo, per second. */
const RETURN = 8;

export interface Echo {
  /** Visible points, tail by tail, x y z; and the normal of whatever each lies against. */
  readonly at: Float64Array;
  readonly touch: Float64Array;
  /** Blows of this frame on the soft spheres, `CONTACT` numbers each. */
  readonly contacts: Float64Array;
  readonly found: number;
  /** Start over from the leaders as they are now, on the table if one is given. */
  reset(strands: Strands, pose: Pose, time: number, world?: World): void;
  /** Remember how the leaders bend; call behind every substep. */
  record(strands: Strands, time: number): void;
  /** `fan` 0 to 1 is how hard the bundle is swung: the faster, the wider the tails spread. */
  build(
    strands: Strands,
    pose: Pose,
    world: World | undefined,
    time: number,
    dt: number,
    fan: number,
  ): void;
}

export function createEcho(tails: readonly Tail[], leaders: number): Echo {
  const stride = leaders * SEGMENTS * 3;
  const history = new Float32Array(SLOTS * stride);
  const times = new Float64Array(SLOTS);
  let head = 0;

  const points = tails.length * TAIL_POINTS;
  const at = new Float64Array(points * 3);
  const offset = new Float64Array(tails.length * SEGMENTS * 3);
  const touching = createTouching(points);
  const { touch } = touching;
  const bins = new Uint8Array(tails.length * SEGMENTS);
  const curl = new Float64Array(tails.length * SEGMENTS * 2);
  let most = 0;
  tails.forEach((tail, t) => {
    for (let s = 0; s < SEGMENTS; s++) {
      const k = t * SEGMENTS + s;
      bins[k] = Math.round((tail.delay * (s / (SEGMENTS - 1)) ** 1.5) / BIN);
      most = Math.max(most, bins[k]!);
      const grow = tail.curl * Math.min(1, (s + 1) / 5);
      curl[k * 2] = grow * Math.cos(tail.phase + s * tail.wave);
      curl[k * 2 + 1] = grow * Math.sin(tail.phase + s * tail.wave);
    }
  });
  /** For each delay bin, where in the history its substep starts. */
  const slots = new Int32Array(most + 1);
  const bulge = Float64Array.from(
    { length: SEGMENTS },
    (_, s) => 0.3 * Math.sin((Math.PI * (s + 1)) / SEGMENTS),
  );
  let fresh = true;

  function record(strands: Strands, time: number): void {
    head = (head + 1) % SLOTS;
    times[head] = time;
    const from = strands.at;
    let out = head * stride;
    for (let l = 0; l < leaders; l++) {
      let k = strands.start[FIRST_TAIL + l]! * 3;
      for (let s = 0; s < SEGMENTS; s++, k += 3, out += 3) {
        const x = from[k + 3]! - from[k]!,
          y = from[k + 4]! - from[k + 1]!,
          z = from[k + 5]! - from[k + 2]!;
        const length = Math.sqrt(x * x + y * y + z * z) || 1;
        history[out] = x / length;
        history[out + 1] = y / length;
        history[out + 2] = z / length;
      }
    }
  }

  /** For every delay bin, the remembered substep nearest to it: they are only a few milliseconds apart. */
  function lookUp(time: number): void {
    let at = head;
    let back = 0;
    for (let bin = 0; bin <= most; bin++) {
      const target = time - bin * BIN;
      while (back < SLOTS - 1) {
        const earlier = (at + SLOTS - 1) % SLOTS;
        if (Math.abs(times[earlier]! - target) > Math.abs(times[at]! - target)) break;
        at = earlier;
        back++;
      }
      slots[bin] = at * stride;
    }
  }

  function build(
    strands: Strands,
    pose: Pose,
    world: World | undefined,
    time: number,
    dt: number,
    fan: number,
  ): void {
    lookUp(time);
    // The neck's end and two directions across it: where each tail is bound.
    const end = (strands.start[NECK_STRAND]! + NECK_POINTS - 1) * 3;
    const n = strands.at;
    let ax = n[end]! - n[end - 3]!,
      ay = n[end + 1]! - n[end - 2]!,
      az = n[end + 2]! - n[end - 1]!;
    let l = Math.hypot(ax, ay, az) || 1;
    ax /= l;
    ay /= l;
    az /= l;
    const d = pose.sx * ax + pose.sy * ay + pose.sz * az;
    let ux = pose.sx - ax * d,
      uy = pose.sy - ay * d,
      uz = pose.sz - az * d;
    l = Math.hypot(ux, uy, uz) || 1;
    ux /= l;
    uy /= l;
    uz /= l;
    const vx = ay * uz - az * uy,
      vy = az * ux - ax * uz,
      vz = ax * uy - ay * ux;
    const keep = Math.exp(-dt * RETURN);
    const sweep = !fresh;
    fresh = false;
    touching.begin(world, dt, sweep);

    for (let t = 0; t < tails.length; t++) {
      const tail = tails[t]!;
      const cos = Math.cos(tail.angle),
        sin = Math.sin(tail.angle);
      const rx = ux * cos + vx * sin,
        ry = uy * cos + vy * sin,
        rz = uz * cos + vz * sin;
      let k = t * TAIL_POINTS * 3;
      let px = n[end]! + rx * 0.008,
        py = n[end + 1]! + ry * 0.008,
        pz = n[end + 2]! + rz * 0.008;
      at[k] = px;
      at[k + 1] = py;
      at[k + 2] = pz;
      const length = tail.length / SEGMENTS;
      const lift = (t % 5) * 0.0013;
      const i0 = tail.leaders[0]! * SEGMENTS * 3,
        i1 = tail.leaders[1]! * SEGMENTS * 3;
      const w0 = tail.weights[0]!,
        w1 = tail.weights[1]!;
      for (let s = 0; s < SEGMENTS; s++) {
        k += 3;
        const j = t * SEGMENTS + s;
        const a = slots[bins[j]!]! + s * 3;
        let x = w0 * history[a + i0]! + w1 * history[a + i1]!;
        let y = w0 * history[a + i0 + 1]! + w1 * history[a + i1 + 1]!;
        let z = w0 * history[a + i0 + 2]! + w1 * history[a + i1 + 2]!;
        // Its own wave and hang, and at the binding the way it is tied.
        const cu = curl[j * 2]!,
          cv = curl[j * 2 + 1]!;
        const out = (s < 3 ? tail.splay * (1 - s / 3) : 0) + tail.splay * fan * bulge[s]!;
        const wild = 1 + fan * 0.45;
        x += (ux * cu + vx * cv) * wild + rx * out;
        y += (uy * cu + vy * cv) * wild + ry * out - (tail.flop * s) / SEGMENTS;
        z += (uz * cu + vz * cv) * wild + rz * out;
        l = Math.sqrt(x * x + y * y + z * z) || 1;
        x /= l;
        y /= l;
        z /= l;
        // What is left of an earlier touch.
        const o = j * 3;
        let dx = x + offset[o]! * keep,
          dy = y + offset[o + 1]! * keep,
          dz = z + offset[o + 2]! * keep;
        l = length / (Math.sqrt(dx * dx + dy * dy + dz * dz) || 1);
        dx *= l;
        dy *= l;
        dz *= l;
        const moved = touching.meet(k, px, py, pz, dx, dy, dz, at, length, lift, t);
        if (moved) {
          dx = at[k]! - px;
          dy = at[k + 1]! - py;
          dz = at[k + 2]! - pz;
        } else {
          at[k] = px + dx;
          at[k + 1] = py + dy;
          at[k + 2] = pz + dz;
        }
        // Shared with the segment above, so a touched tail leaves in a smooth bend and not in a zigzag.
        const p = s > 0 ? o - 3 : o;
        offset[o] = (dx / length - x) * 0.6 + offset[p]! * 0.4;
        offset[o + 1] = (dy / length - y) * 0.6 + offset[p + 1]! * 0.4;
        offset[o + 2] = (dz / length - z) * 0.6 + offset[p + 2]! * 0.4;
        px = at[k]!;
        py = at[k + 1]!;
        pz = at[k + 2]!;
      }
    }
  }

  return {
    at,
    touch,
    contacts: touching.contacts,
    get found() {
      return touching.found;
    },
    reset(strands, pose, time, world) {
      for (let i = SLOTS - 1; i >= 0; i--) record(strands, time - i * 0.004);
      fresh = true;
      offset.fill(0);
      touching.forget();
      build(strands, pose, world, time, 0, 0);
      // The next frame sweeps from here.
      fresh = false;
    },
    record,
    build,
  };
}
