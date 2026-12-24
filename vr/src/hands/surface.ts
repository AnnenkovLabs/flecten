// The glove's one seamless skin: a padded smooth union of capsules round the rest pose, meshed once.
import { BufferAttribute, type BufferGeometry, Color, Vector3 } from "three";
import { surfaceNets } from "../mascot/mesher";
import { CHAINS, RADII, REST } from "./rig";

/** The mesher works in a box of body units around the origin, longest along x. */
const SCALE = 10;
const MIDDLE = -0.09;
const CELL = 0.0066;
/** The slit kept open between neighbouring fingers, wider than a mesh cell. */
const SLIT = 0.0084;

interface Capsule {
  a: Vector3;
  b: Vector3;
  from: number;
  to: number;
  /** How much flatter than round, back to palm. */
  flat: number;
}

const capsule = (a: Vector3, b: Vector3, from: number, to: number, flat = 1): Capsule => ({
  a,
  b,
  from,
  to,
  flat,
});

const bone = (i: number, j: number, flat = 1): Capsule =>
  capsule(REST.at[i]!, REST.at[j]!, RADII[i]!, RADII[j]!, flat);

/** Signed distance to a capsule; `along` is left at the place of the nearest point, 0 to 1. */
let along = 0;
function distance(c: Capsule, x: number, y: number, z: number): number {
  const bx = c.b.x - c.a.x,
    by = (c.b.y - c.a.y) * c.flat,
    bz = c.b.z - c.a.z;
  const px = x - c.a.x,
    py = (y - c.a.y) * c.flat,
    pz = z - c.a.z;
  const t = Math.max(0, Math.min(1, (px * bx + py * by + pz * bz) / (bx * bx + by * by + bz * bz)));
  along = t;
  const dx = px - bx * t,
    dy = py - by * t,
    dz = pz - bz * t;
  const d = Math.sqrt(dx * dx + dy * dy + dz * dz) - c.from - (c.to - c.from) * t;
  return c.flat === 1 ? d : d * 0.9;
}

function smin(a: number, b: number, k: number): number {
  const h = Math.max(k - Math.abs(a - b), 0) / k;
  return Math.min(a, b) - h * h * k * 0.25;
}

const PALM: Capsule[] = [
  // The wrist, oval, and the four metacarpals fanning out of it.
  capsule(new Vector3(0, 0, 0), new Vector3(0, 0, -0.022), 0.0295, 0.03, 1.3),
  ...CHAINS.slice(1).map((chain) => bone(chain[1]!, chain[2]!, 1.15)),
  // The padding that domes the back of the hand.
  capsule(new Vector3(-0.006, 0.004, -0.036), new Vector3(0.012, 0.004, -0.064), 0.024, 0.024, 1.5),
  // The ball of the thumb and the web up to the first finger.
  bone(1, 2),
  capsule(REST.at[2]!, new Vector3(-0.028, -0.003, -0.066), 0.011, 0.011, 1.4),
  // The heel under the little finger.
  capsule(
    new Vector3(0.018, -0.004, -0.02),
    new Vector3(0.034, -0.004, -0.062),
    0.018,
    0.015,
    1.15,
  ),
];
const DIGITS = CHAINS.map((chain) =>
  chain.slice(2, -1).map((joint, i) => bone(joint, chain[i + 3]!)),
);
/** The middle planes between neighbouring fingers: a point of each, and the way across it. */
const BETWEEN = CHAINS.slice(1, -1).map((chain, i) => {
  const next = CHAINS[i + 2]!;
  const one = REST.at[chain[2]!]!,
    two = REST.at[next[2]!]!;
  const way = REST.at[chain[5]!]!.clone()
    .sub(one)
    .normalize()
    .add(REST.at[next[5]!]!.clone().sub(two).normalize())
    .normalize();
  return { x: (one.x + two.x) / 2, z: (one.z + two.z) / 2, acrossX: -way.z, acrossZ: way.x };
});

const across = (plane: (typeof BETWEEN)[number], x: number, z: number): number =>
  (x - plane.x) * plane.acrossX + (z - plane.z) * plane.acrossZ;

function glove(x: number, y: number, z: number): number {
  const outside = Math.max(
    Math.abs(x + 0.01) - 0.092,
    Math.abs(y + 0.008) - 0.046,
    Math.abs(z + 0.072) - 0.122,
  );
  if (outside > 0.006) return outside;
  let palm = 1;
  for (const c of PALM) palm = smin(palm, distance(c, x, y, z), 0.015);
  let d = palm;
  DIGITS.forEach((digit, i) => {
    let one = 1;
    for (const c of digit) one = smin(one, distance(c, x, y, z), 0.008);
    // Each finger grows out of the palm, never into its neighbour.
    let grown = smin(palm, one, 0.008);
    // Pressed flat where it would meet its neighbour, so the two never grow into one. 0 is the thumb.
    if (i > 1) grown = Math.max(grown, SLIT / 2 - across(BETWEEN[i - 2]!, x, z));
    if (i > 0 && i < 4) grown = Math.max(grown, SLIT / 2 + across(BETWEEN[i - 1]!, x, z));
    d = Math.min(d, grown);
  });
  return d;
}

const smooth = (edge: number, width: number, s: number): number => {
  const t = Math.max(0, Math.min(1, (s - edge) / (2 * width) + 0.5));
  return t * t * (3 - 2 * t);
};

/** Each digit's line from its root: the capsules, their joints and how far along they start. */
const LINES = CHAINS.map((chain) => {
  const joints = chain.slice(1);
  let length = 0;
  const parts = joints.slice(0, -1).map((joint, i) => {
    const c = bone(joint, joints[i + 1]!, i === 0 && joint !== 1 ? 1.15 : 1);
    const start = length;
    length += c.a.distanceTo(c.b);
    const way = c.b.clone().sub(c.a).normalize();
    const up = REST.up[joint]!.clone().addScaledVector(way, -way.dot(REST.up[joint]!)).normalize();
    const side = way.clone().cross(up);
    return { c, joint, start, length: c.a.distanceTo(c.b), up, side };
  });
  return { parts, knuckle: parts[1]!.start, length };
});
/** Half widths of the bends: at the root, the knuckle and the two joints past it. */
const BEND = [0.014, 0.013, 0.01, 0.009];

const point = new Vector3();

/**
 * Up to four bones and their weights for a point of the rest surface, and where its stitches lie: across
 * and over its digit, how far along it, and how much it belongs to the round of a digit at all.
 */
function weigh(
  x: number,
  y: number,
  z: number,
  index: Uint16Array,
  weight: Float32Array,
  knit: Float32Array,
): void {
  const near = LINES.map((line) => {
    let d = Infinity,
      s = 0,
      on = line.parts[0]!,
      t = 0;
    for (const part of line.parts) {
      const here = distance(part.c, x, y, z);
      if (here >= d) continue;
      d = here;
      on = part;
      t = along;
      // Before the root counts as behind it, so the wrist keeps its own vertices.
      s = part.start + along * part.length;
      if (part.start === 0 && along === 0) s = z - part.c.a.z > 0 ? part.c.a.z - z : 0;
    }
    return { d, s, on, t };
  });
  let first = 0;
  for (let i = 1; i < near.length; i++) if (near[i]!.d < near[first]!.d) first = i;
  const { s: far, on, t: part } = near[first]!;
  point.set(x, y, z).sub(on.c.a).addScaledVector(on.c.b, -part).addScaledVector(on.c.a, part);
  const from = first === 0 ? 0.018 : LINES[first]!.knuckle + 0.004;
  // Round its digit past the root, and flat again over the tip, where the columns would all run together.
  const round =
    smooth(from + 0.008, 0.008, far) * (1 - smooth(LINES[first]!.length - 0.005, 0.005, far));
  knit.set([point.dot(on.side), point.dot(on.up), far, round]);
  const onFinger = far > LINES[first]!.knuckle + 0.006;
  const sum = new Map<number, number>();
  const add = (joint: number, w: number) => sum.set(joint, (sum.get(joint) ?? 0) + w);
  near.forEach(({ d, s }, i) => {
    if (onFinger && i !== first) return;
    const line = LINES[i]!;
    const share = Math.exp(-(d - near[first]!.d) / 0.005);
    if (share < 0.02) return;
    let left = share,
      joint = 0;
    for (let j = 0; j < line.parts.length; j++) {
      const t = smooth(line.parts[j]!.start, BEND[j]!, s);
      add(joint, left * (1 - t));
      left *= t;
      joint = line.parts[j]!.joint;
    }
    add(joint, left);
  });
  const top = [...sum].sort((a, b) => b[1] - a[1]).slice(0, 4);
  const total = top.reduce((all, [, w]) => all + w, 0);
  top.forEach(([joint, w], i) => {
    index[i] = joint;
    weight[i] = w / total;
  });
}

/** Position, normal, colour, stitches and skin of the right glove, without its cuff. */
export function gloveSurface(wool: number): BufferGeometry {
  const geometry = surfaceNets(
    (u, v, w) => glove(v / SCALE, w / SCALE, u / SCALE + MIDDLE) * SCALE,
    CELL * SCALE,
    0.05,
  );
  const position = geometry.getAttribute("position").array as Float32Array;
  const normal = geometry.getAttribute("normal").array as Float32Array;
  const occlusion = geometry.getAttribute("occlusion");
  const count = occlusion.count;
  const color = new Float32Array(count * 3);
  const knit = new Float32Array(count * 4);
  const skinIndex = new Uint16Array(count * 4);
  const skinWeight = new Float32Array(count * 4);
  const tone = new Color(wool);
  for (let i = 0; i < count; i++) {
    const at = i * 3;
    const x = position[at + 1]! / SCALE,
      y = position[at + 2]! / SCALE,
      z = position[at]! / SCALE + MIDDLE;
    position.set([x, y, z], at);
    normal.set([normal[at + 1]!, normal[at + 2]!, normal[at]!], at);
    // Darker in the creases and a little towards the palm.
    const shade =
      (0.7 + 0.3 * occlusion.getX(i)) * (0.93 + 0.07 * Math.min(1, normal[at + 1]! + 1));
    color.set([tone.r * shade, tone.g * shade, tone.b * shade], at);
    weigh(
      x,
      y,
      z,
      skinIndex.subarray(i * 4, i * 4 + 4),
      skinWeight.subarray(i * 4, i * 4 + 4),
      knit.subarray(i * 4, i * 4 + 4),
    );
  }
  geometry.deleteAttribute("occlusion");
  geometry.setAttribute("color", new BufferAttribute(color, 3));
  geometry.setAttribute("knit", new BufferAttribute(knit, 4));
  geometry.setAttribute("skinIndex", new BufferAttribute(skinIndex, 4));
  geometry.setAttribute("skinWeight", new BufferAttribute(skinWeight, 4));
  return geometry;
}
