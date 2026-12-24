// TypeScript port of shape2() and body() from reference-mascot.
import type { Character } from "./characters";

const clamp = (v: number, a: number, b: number): number => Math.max(a, Math.min(b, v));
function smin(a: number, b: number, k: number): number {
  const h = Math.max(k - Math.abs(a - b), 0) / k;
  return Math.min(a, b) - h * h * k * 0.25;
}
function box(x: number, y: number, bx: number, by: number, r: number): number {
  const qx = Math.abs(x) - bx + r;
  const qy = Math.abs(y) - by + r;
  return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r;
}
function hexagon(x: number, y: number, r: number): number {
  const kx = -0.866025404;
  x = Math.abs(x);
  y = Math.abs(y);
  const d = 2 * Math.min(kx * x + 0.5 * y, 0);
  x -= d * kx;
  y -= d * 0.5;
  x -= clamp(x, -0.577350269 * r, 0.577350269 * r);
  y -= r;
  return Math.hypot(x, y) * Math.sign(y);
}
function teardrop(x: number, y: number, r1: number, r2: number, h: number): number {
  x = Math.abs(x);
  const b = (r1 - r2) / h;
  const a = Math.sqrt(1 - b * b);
  const k = -b * x + a * y;
  if (k < 0) return Math.hypot(x, y) - r1;
  if (k > a * h) return Math.hypot(x, y - h) - r2;
  return a * x + b * y - r1;
}
function star(x: number, y: number, r: number, rf: number): number {
  const k1x = 0.809016994375;
  const k1y = -0.587785252292;
  x = Math.abs(x);
  let d = 2 * Math.max(k1x * x + k1y * y, 0);
  x -= d * k1x;
  y -= d * k1y;
  d = 2 * Math.max(-k1x * x + k1y * y, 0);
  x -= d * -k1x;
  y -= d * k1y;
  x = Math.abs(x);
  y -= r;
  const bx = rf * -k1y;
  const by = rf * k1x - 1;
  const h = clamp((x * bx + y * by) / (bx * bx + by * by), 0, r);
  return Math.hypot(x - bx * h, y - by * h) * Math.sign(y * bx - x * by);
}

function outline(id: number, x: number, y: number): number {
  switch (id) {
    case 0:
      return Math.hypot(x, y) - 0.04;
    case 1:
      return smin(box(x, y, 0.34, 0.36, 0), Math.hypot(x, y) - 0.3, 0.16);
    case 2:
      return hexagon(y, x, 0.44);
    case 3: {
      let d = Math.hypot(x, y) - 0.2;
      for (let i = 0; i < 4; i++) {
        const a = 1.5707963 * i;
        d = smin(d, Math.hypot(x - 0.5 * Math.cos(a), y - 0.5 * Math.sin(a)) - 0.1, 0.2);
      }
      return d;
    }
    case 4:
      return teardrop(x, y + 0.3, 0.3, 0, 0.76);
    case 5:
      return (Math.hypot(x, y) - (0.44 + 0.105 * Math.cos(5 * Math.atan2(x, y)))) * 0.9;
    case 6:
      return star(x, y + 0.1, 0.78, 0.4);
    default: {
      // Ghost: a scalloped hem.
      const t = clamp(y / -0.4, 0, 1);
      y -= 0.17 * (1 - Math.abs(Math.cos(x * 5.6))) * t * t * (3 - 2 * t);
      return box(x, y + 0.04, 0.5, 0.64, y > 0.1 ? 0.46 : 0.08);
    }
  }
}

export type Sdf = (x: number, y: number, z: number) => number;

/** How far in from its edge a stuffed shape reaches its full depth. */
const RIM = 0.45;
const AROUND = [
  [0.13, 0],
  [-0.13, 0],
  [0, 0.13],
  [0, -0.13],
  [0.09, 0.09],
  [-0.09, 0.09],
  [0.09, -0.09],
  [-0.09, -0.09],
] as const;

/** Stuffed like a toy: no flat side anywhere, fullest in the middle, its points thinning to their tips.
 *  The silhouette from the front is the outline rounded by `r`, the same as the extruded cushion's. */
function stuffed(character: Character): Sdf {
  const [thick, r, bulge] = character.body;
  const full = Math.max(thick - r, 0) + bulge + r;
  return (x, y, z) => {
    const edge = r - outline(character.outline, x, y);
    // The distance to an outline folds along the middle of every point. Averaged away from the edge, the fold
    // is gone and the silhouette stays where it was.
    let near = 0;
    for (const [dx, dy] of AROUND) near += r - outline(character.outline, x + dx, y + dy);
    const inside = edge + (near / AROUND.length - edge) * clamp(edge / 0.16, 0, 1);
    const rim = Math.max(0, 1 - inside / RIM);
    const out = clamp((Math.hypot(x, y + 0.1) - 0.3) / 0.7, 0, 1);
    const deep = full * (1 - 0.45 * out * out * (3 - 2 * out));
    return (Math.hypot(rim, z / deep) - 1) * Math.min(RIM, deep);
  };
}

/** A soft cushion: the outline is extruded, rounded and thickest in the middle. */
function cushion(character: Character): Sdf {
  if (character.stuffed) return stuffed(character);
  const [thick, r, bulge] = character.body;
  return (x, y, z) => {
    const h = Math.max(thick - r, 0) + bulge * Math.exp(-(x * x + y * y) * 1.4);
    const wx = outline(character.outline, x, y);
    const wy = Math.abs(z) - h;
    return Math.min(Math.max(wx, wy), 0) + Math.hypot(Math.max(wx, 0), Math.max(wy, 0)) - r;
  };
}

/** The plush behind: two halves at ±x pressed into one soft form, and a round tail above the crease. */
export interface Seat {
  x: number;
  y: number;
  z: number;
  /** Half width, half height and half depth of one half. */
  r: number;
  high: number;
  deep: number;
  tail: { y: number; z: number; r: number };
}

/** How far the behind stands out, as a share of the body's depth there. */
const BULGE = 0.28;
/** How deep inside the back its middle sits, so it rises out of it in one clean arc. */
const SUNK = 0.2;
/** Its fullest point hangs a little below its middle: this much down for each step back. */
const SAG = 0.3;

export function seatOf(character: Character): Seat | undefined {
  if (!character.cushions) return undefined;
  const [x, y, r] = character.cushions;
  const body = cushion(character);
  const backOf = (at: number, height: number): number => {
    let z = -1.3;
    while (z < 0 && body(at, height, z) > 0) z += 0.005;
    return z;
  };
  const back = backOf(x, y);
  const high = r * 0.76;
  const seat = {
    x,
    y,
    r,
    high,
    deep: -back * 2 * BULGE + SUNK,
    z: back + SUNK,
    tail: { y: y + high * 0.72, z: 0, r: 0.115 },
  };
  // The tail sits on the crease, a little sunk into the two halves.
  let z = -1.6;
  while (
    z < 0 &&
    Math.min(
      halfOf(seat, -x, seat.tail.y, z),
      halfOf(seat, x, seat.tail.y, z),
      body(0, seat.tail.y, z),
    ) > 0.03
  )
    z += 0.005;
  seat.tail.z = z - seat.tail.r * 0.3;
  return seat;
}

/** How far a point is from one half. */
export function halfOf(seat: Seat, x: number, y: number, z: number): number {
  const down = y - seat.y - Math.min(0, z - seat.z) * SAG;
  const k0 = Math.hypot(x / seat.r, down / seat.high, (z - seat.z) / seat.deep);
  const k1 = Math.hypot(x / seat.r ** 2, down / seat.high ** 2, (z - seat.z) / seat.deep ** 2);
  return k1 > 1e-6 ? (k0 * (k0 - 1)) / k1 : -seat.high;
}

/** The body with its stubby arms, feet and back cushions sewn on, smoothly. */
export function bodyOf(character: Character): Sdf {
  const body = cushion(character);
  const seat = seatOf(character);
  const { shoulder, hand, radius } = character.arm;
  const [ax, ay] = shoulder;
  const bx = hand[0] - ax;
  const by = hand[1] - ay;
  // Where the outline ends under each foot.
  let foot = -1.2;
  if (character.feet) while (foot < 0 && body(0.3, foot, 0) > 0) foot += 0.01;
  return (x, y, z) => {
    let d = body(x, y, z);
    const side = Math.abs(x);
    if (radius > 0) {
      const t = clamp(((side - ax) * bx + (y - ay) * by) / (bx * bx + by * by), 0, 1);
      // A little wider at the hand, like a mitten.
      const limb =
        Math.hypot(side - ax - bx * t, y - ay - by * t, z - 0.05 * t) - radius * (0.92 + 0.14 * t);
      d = smin(d, limb, 0.12);
    }
    if (character.feet)
      d = smin(
        d,
        (Math.hypot(side - 0.3, (y - foot - 0.02) * 1.35, (z - 0.34) * 0.8) - 0.19) * 0.9,
        0.07,
      );
    if (seat) {
      // One continuous form: the two halves share a soft crease and grow out of the body.
      const rump = smin(halfOf(seat, x - seat.x, y, z), halfOf(seat, x + seat.x, y, z), 0.07);
      d = smin(d, rump, 0.17);
      d = smin(d, Math.hypot(x, y - seat.tail.y, z - seat.tail.z) - seat.tail.r, 0.035);
    }
    return d;
  };
}
