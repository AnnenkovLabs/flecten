/** What the straps can meet: a few spheres and the table top, in world space. */
export const SPHERES = 6;

export interface World {
  /** Spheres as x, y, z, radius: now, and at the previous frame. */
  readonly now: Float64Array;
  readonly before: Float64Array;
  /** Table top centre and the turn of the table. */
  readonly top: { x: number; y: number; z: number; cos: number; sin: number };
  used: number;
  /** The first `soft` spheres are the cushions, which feel blows. */
  soft: number;
  place(index: number, x: number, y: number, z: number, radius: number): void;
  table(x: number, y: number, z: number, yaw: number): void;
  /** End of the frame: where the spheres are is where they were. */
  keep(): void;
}

export function createWorld(): World {
  const now = new Float64Array(SPHERES * 4);
  const before = new Float64Array(SPHERES * 4);
  const top = { x: 0, y: -100, z: 0, cos: 1, sin: 0 };
  const world: World = {
    now,
    before,
    top,
    used: 0,
    soft: 0,
    place(index, x, y, z, radius) {
      const k = index * 4;
      // A sphere seen for the first time, or jumping, does not sweep from where it was.
      const fresh =
        index >= world.used ||
        Math.hypot(x - before[k]!, y - before[k + 1]!, z - before[k + 2]!) > 0.3;
      now[k] = x;
      now[k + 1] = y;
      now[k + 2] = z;
      now[k + 3] = radius;
      if (fresh) before.set(now.subarray(k, k + 4), k);
      world.used = Math.max(world.used, index + 1);
    },
    table(x, y, z, yaw) {
      top.x = x;
      top.y = y;
      top.z = z;
      top.cos = Math.cos(yaw);
      top.sin = Math.sin(yaw);
    },
    keep() {
      before.set(now);
    },
  };
  return world;
}
