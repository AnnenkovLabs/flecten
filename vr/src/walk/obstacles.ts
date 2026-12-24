/** Where a person can be: inside the walls and clear of the furniture. One table, from room/layout. */
import {
  CAT,
  CORNER,
  FAR_YAW,
  FIREPLACE,
  onFarWall,
  SEAT,
  SHELF,
  TABLE,
  TREE,
} from "../room/layout";

/** From the walls to the head, metres. */
const WALL = 0.3;
/** The spot slides off a blocked place to a free one this near, metres. */
const REACH = 0.4;

/**
 * A rounded rectangle on the floor: a circle has no half sizes. `gap` is how far the head stays off it,
 * `height` how high it hides the floor behind it from the laser.
 */
interface Block {
  x: number;
  z: number;
  halfW: number;
  halfD: number;
  round: number;
  yaw: number;
  gap: number;
  height: number;
}

const circle = (x: number, z: number, round: number, gap: number, height: number): Block => ({
  x,
  z,
  halfW: 0,
  halfD: 0,
  round,
  yaw: 0,
  gap,
  height,
});

/** The stool with the teammate on it; it moves along the table. */
const seat = circle(SEAT.x, SEAT.z, 0.24, 0.2, 1.35);
const [hearthX, hearthZ] = onFarWall(FIREPLACE.u, 0.34);

const BLOCKS: readonly Block[] = [
  { ...TABLE, round: 0, yaw: 0, gap: 0.2, height: 0.76 },
  seat,
  {
    x: hearthX,
    z: hearthZ,
    halfW: 0.84,
    halfD: 0.34,
    round: 0,
    yaw: FAR_YAW,
    gap: 0.2,
    height: 1.2,
  },
  {
    x: SHELF.x + 0.19,
    z: SHELF.z,
    halfW: 0.17,
    halfD: SHELF.width / 2 + 0.03,
    round: 0,
    yaw: 0,
    gap: 0.2,
    height: 1,
  },
  // The crown and the presents under it.
  circle(TREE.x, TREE.z, TREE.radius + 0.03, 0.15, TREE.height),
  // The cat on its pouf, and the plant that hangs beside it.
  circle(CAT.x, CAT.z, 0.28, 0.2, 0.55),
  circle(-2, -2.1, 0.12, 0.1, 0),
];

const WALLS = [CORNER.farLeft, CORNER.farRight, CORNER.nearRight, CORNER.nearLeft].map(
  (a, i, all) => {
    const b = all[(i + 1) % all.length]!;
    const length = Math.hypot(b[0] - a[0], b[1] - a[1]);
    return { x: a[0], z: a[1], nx: -(b[1] - a[1]) / length, nz: (b[0] - a[0]) / length };
  },
);

export function seatAt(x: number, z: number): void {
  seat.x = x;
  seat.z = z;
}

/** Metres from a floor point to a block's own outline; negative inside. */
function outline(block: Block, x: number, z: number): number {
  const c = Math.cos(block.yaw);
  const s = Math.sin(block.yaw);
  const dx = x - block.x;
  const dz = z - block.z;
  const qx = Math.abs(dx * c - dz * s) - block.halfW;
  const qz = Math.abs(dx * s + dz * c) - block.halfD;
  return Math.hypot(Math.max(qx, 0), Math.max(qz, 0)) + Math.min(Math.max(qx, qz), 0) - block.round;
}

function walls(x: number, z: number): number {
  let least = Number.POSITIVE_INFINITY;
  for (const wall of WALLS)
    least = Math.min(least, (x - wall.x) * wall.nx + (z - wall.z) * wall.nz);
  return least;
}

/** How free a floor point is: metres to the nearest limit, negative when a head may not be there. */
export function clearance(x: number, z: number): number {
  let least = walls(x, z) - WALL;
  for (const block of BLOCKS) least = Math.min(least, outline(block, x, z) - block.gap);
  return least;
}

export interface Place {
  x: number;
  z: number;
}

/** Pushes a point out of whatever it is in, the shortest way. */
function push(into: Place): boolean {
  const e = 0.001;
  for (let i = 0; i < 6; i++) {
    const { x, z } = into;
    const free = clearance(x, z);
    if (free >= -1e-4) return true;
    const gx = clearance(x + e, z) - clearance(x - e, z);
    const gz = clearance(x, z + e) - clearance(x, z - e);
    const length = Math.hypot(gx, gz);
    if (length === 0) break;
    into.x += (gx / length) * (5e-4 - free);
    into.z += (gz / length) * (5e-4 - free);
  }
  return clearance(into.x, into.z) >= -1e-3;
}

/** A step from `from` towards `to` that stays clear, sliding along what is in the way. */
export function slide(from: Place, to: Place, into: Place): Place {
  const start = clearance(from.x, from.z);
  into.x = to.x;
  into.z = to.z;
  // Real steps can leave the head inside something: from there only the way out is open.
  if (start < -0.01 ? clearance(to.x, to.z) < start : !push(into)) {
    into.x = from.x;
    into.z = from.z;
  }
  return into;
}

/** The free point for a laser on the floor at (x, z), or false. Outside the room there is none. */
export function landing(x: number, z: number, into: Place): boolean {
  if (walls(x, z) < 0) return false;
  into.x = x;
  into.z = z;
  if (push(into) && Math.hypot(into.x - x, into.z - z) <= REACH) return true;
  // Wedged between two things the push goes round and round: look about instead.
  for (let r = 0.05; r <= REACH; r += 0.05)
    for (let i = 0; i < 24; i++) {
      into.x = x + Math.cos((i / 12) * Math.PI) * r;
      into.z = z + Math.sin((i / 12) * Math.PI) * r;
      if (clearance(into.x, into.z) >= 0) return true;
    }
  return false;
}

/** Is this point in the air inside a wall or a piece of furniture? */
export function solid(x: number, y: number, z: number): boolean {
  if (walls(x, z) < 0.06) return true;
  return BLOCKS.some((block) => y < block.height && outline(block, x, z) < 0);
}

/** Does furniture stand between this point in the air and this point of the floor? */
export function hidden(from: { x: number; y: number; z: number }, to: Place): boolean {
  const dx = to.x - from.x;
  const dz = to.z - from.z;
  const steps = Math.ceil(Math.hypot(dx, from.y, dz) / 0.05);
  for (let i = 1; i <= steps; i++) {
    const t = i / steps;
    const x = from.x + dx * t;
    const y = from.y * (1 - t);
    const z = from.z + dz * t;
    for (const block of BLOCKS) if (y < block.height && outline(block, x, z) < 0) return true;
  }
  return false;
}
