import { TABLE } from "../room/layout";
import { FIRST_TAIL, type Strands } from "./strands";
import type { World } from "./world";

/** Half thickness of a strap plus a little air. */
const SKIN = 0.003;
const BUCKETS = 1024;

/** The room's table top is a superellipse of this power; a strap past its rounded rim hangs. */
const POWER = 2.7;
export const onTable = (world: World, x: number, z: number): boolean => {
  const { top } = world;
  const rx = x - top.x,
    rz = z - top.z;
  const across = Math.abs(rx * top.cos - rz * top.sin) / (TABLE.halfW - 0.008);
  const deep = Math.abs(rx * top.sin + rz * top.cos) / (TABLE.halfD - 0.008);
  return across < 1 && deep < 1 && across ** POWER + deep ** POWER < 1;
};

/** One substep of the solved points against the spheres and the table; `t` is how far into the frame. */
export function collide(strands: Strands, world: World, t: number, steps: number): void {
  const { at, old, inverse, touch } = strands;
  const { now, before, top, used } = world;
  const was = t - 1 / steps;
  for (let i = 0; i < strands.points; i++) {
    if (inverse[i] === 0) continue;
    const k = i * 3;
    touch[k] = touch[k + 1] = touch[k + 2] = 0;
    for (let b = 0; b < used; b++) {
      const q = b * 4;
      const mx = now[q]! - before[q]!,
        my = now[q + 1]! - before[q + 1]!,
        mz = now[q + 2]! - before[q + 2]!;
      const cx = before[q]! + mx * t,
        cy = before[q + 1]! + my * t,
        cz = before[q + 2]! + mz * t;
      const R = now[q + 3]! + SKIN;
      const x1 = at[k]! - cx,
        y1 = at[k + 1]! - cy,
        z1 = at[k + 2]! - cz;
      const x0 = old[k]! - (before[q]! + mx * was),
        y0 = old[k + 1]! - (before[q + 1]! + my * was),
        z0 = old[k + 2]! - (before[q + 2]! + mz * was);
      const dx = x1 - x0,
        dy = y1 - y0,
        dz = z1 - z0;
      const d2 = dx * dx + dy * dy + dz * dz;
      const e2 = x1 * x1 + y1 * y1 + z1 * z1;
      // Too far to have crossed it in this step.
      if (e2 > R * R && e2 > 2 * (R * R + d2)) continue;
      const along = x0 * dx + y0 * dy + z0 * dz;
      const u = d2 > 0 ? Math.min(1, Math.max(0, -along / d2)) : 1;
      if ((x0 + dx * u) ** 2 + (y0 + dy * u) ** 2 + (z0 + dz * u) ** 2 >= R * R) continue;
      const outside = x0 * x0 + y0 * y0 + z0 * z0 - R * R;
      let nx = x1,
        ny = y1,
        nz = z1;
      // Fast points: stop at where the path entered, so nothing passes through.
      if (outside >= -1e-5 && d2 > 0) {
        const enter = Math.max(
          0,
          (-along - Math.sqrt(Math.max(0, along * along - d2 * Math.max(0, outside)))) / d2,
        );
        nx = x0 + dx * enter;
        ny = y0 + dy * enter;
        nz = z0 + dz * enter;
      }
      let l = Math.sqrt(nx * nx + ny * ny + nz * nz) || 1;
      nx /= l;
      ny /= l;
      nz /= l;
      const into = dx * nx + dy * ny + dz * nz;
      const tx = dx - nx * into,
        ty = dy - ny * into,
        tz = dz - nz * into;
      // Rest on the surface and slide the rest of the way, with the friction of suede on wool.
      let px = nx * R + tx * 0.5,
        py = ny * R + ty * 0.5,
        pz = nz * R + tz * 0.5;
      l = R / (Math.sqrt(px * px + py * py + pz * pz) || 1);
      px *= l;
      py *= l;
      pz *= l;
      at[k] = cx + px;
      at[k + 1] = cy + py;
      at[k + 2] = cz + pz;
      // Its speed is now the surface's, plus what is left of the slide and a little spring off.
      const off = into < 0 ? -into * 0.12 : into;
      old[k] = at[k]! - (mx / steps + tx * 0.82 + nx * off);
      old[k + 1] = at[k + 1]! - (my / steps + ty * 0.82 + ny * off);
      old[k + 2] = at[k + 2]! - (mz / steps + tz * 0.82 + nz * off);
      touch[k] = nx;
      touch[k + 1] = ny;
      touch[k + 2] = nz;
    }
    const height = top.y + SKIN;
    if (at[k + 1]! < height && old[k + 1]! > top.y - 0.04 && onTable(world, at[k]!, at[k + 2]!)) {
      at[k + 1] = height;
      old[k] = at[k]! - (at[k]! - old[k]!) * 0.7;
      old[k + 1] = height;
      old[k + 2] = at[k + 2]! - (at[k + 2]! - old[k + 2]!) * 0.7;
      touch[k + 1] = 1;
    }
  }
}

/** Straps push each other apart, so a bundle keeps its volume. Once a frame is enough. */
export function createSeparator(strands: Strands, apart: number): () => void {
  const { at, old, start, points } = strands;
  const cell = apart * 1.8;
  const heads = new Int32Array(BUCKETS);
  const next = new Int32Array(points);
  const strandOf = new Int32Array(points);
  for (let s = 0; s < strands.count; s++)
    strandOf.fill(s, start[s]!, start[s]! + strands.length[s]!);
  const bucket = (x: number, y: number, z: number): number =>
    (Math.imul(x, 73856093) ^ Math.imul(y, 19349663) ^ Math.imul(z, 83492791)) & (BUCKETS - 1);
  return () => {
    heads.fill(-1);
    for (let i = start[FIRST_TAIL]!; i < points; i++) {
      // The bound ends sit closer than this on purpose.
      if (i - start[strandOf[i]!]! < 2) continue;
      const k = i * 3;
      const x = at[k]! / cell,
        y = at[k + 1]! / cell,
        z = at[k + 2]! / cell;
      const cx = Math.floor(x),
        cy = Math.floor(y),
        cz = Math.floor(z);
      const nx = x - cx < 0.5 ? -1 : 1,
        ny = y - cy < 0.5 ? -1 : 1,
        nz = z - cz < 0.5 ? -1 : 1;
      for (let c = 0; c < 8; c++) {
        let j = heads[bucket(cx + (c & 1 ? nx : 0), cy + (c & 2 ? ny : 0), cz + (c & 4 ? nz : 0))]!;
        for (; j >= 0; j = next[j]!) {
          if (strandOf[j] === strandOf[i]) continue;
          const m = j * 3;
          const dx = at[k]! - at[m]!,
            dy = at[k + 1]! - at[m + 1]!,
            dz = at[k + 2]! - at[m + 2]!;
          const d2 = dx * dx + dy * dy + dz * dz;
          if (d2 >= apart * apart || d2 < 1e-10) continue;
          const push = (apart / Math.sqrt(d2) - 1) * 0.14;
          // Most of the push moves the old position too, so it does not turn into speed.
          at[k] = at[k]! + dx * push;
          at[k + 1] = at[k + 1]! + dy * push;
          at[k + 2] = at[k + 2]! + dz * push;
          old[k] = old[k]! + dx * push * 0.85;
          old[k + 1] = old[k + 1]! + dy * push * 0.85;
          old[k + 2] = old[k + 2]! + dz * push * 0.85;
          at[m] = at[m]! - dx * push;
          at[m + 1] = at[m + 1]! - dy * push;
          at[m + 2] = at[m + 2]! - dz * push;
          old[m] = old[m]! - dx * push * 0.85;
          old[m + 1] = old[m + 1]! - dy * push * 0.85;
          old[m + 2] = old[m + 2]! - dz * push * 0.85;
        }
      }
      const own = bucket(cx, cy, cz);
      next[i] = heads[own]!;
      heads[own] = i;
    }
  };
}
