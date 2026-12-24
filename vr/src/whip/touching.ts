import { onTable } from "./collide";
import type { World } from "./world";

/** Contact for the visible tails, one point at a time, keeping each segment's length exact. */

const SKIN = 0.003;
export const CONTACTS = 128;
/** Numbers per blow: sphere, tail, speed, seconds into the frame, point, velocity. */
export const CONTACT = 10;

export interface Touching {
  readonly touch: Float64Array;
  readonly contacts: Float64Array;
  found: number;
  begin(world: World | undefined, dt: number, sweep: boolean): void;
  forget(): void;
  /**
   * The point wants to be at `p + d`; `at[k]` still holds where it was last frame.
   * When something is in the way, writes where it goes instead and returns true.
   */
  meet(
    k: number,
    px: number,
    py: number,
    pz: number,
    dx: number,
    dy: number,
    dz: number,
    at: Float64Array,
    length: number,
    lift: number,
    tail: number,
  ): boolean;
}

export function createTouching(points: number): Touching {
  const touch = new Float64Array(points * 3);
  const contacts = new Float64Array(CONTACTS * CONTACT);
  const held = new Uint8Array(points);
  let world: World | undefined;
  let step = 0;
  let sweep = false;

  const touching: Touching = {
    touch,
    contacts,
    found: 0,
    begin(next, dt, move) {
      world = next;
      step = dt;
      sweep = move && dt > 0;
      touching.found = 0;
    },
    forget() {
      touch.fill(0);
      held.fill(0);
      touching.found = 0;
    },
    meet(k, px, py, pz, dx, dy, dz, at, length, lift, tail) {
      touch[k] = touch[k + 1] = touch[k + 2] = 0;
      if (!world) return false;
      const { now, before, top, used, soft } = world;
      let cx = px + dx,
        cy = py + dy,
        cz = pz + dz;
      const i = k / 3;
      const was = held[i]!;
      let contact = 0;
      let moved = false;
      for (let b = 0; b < used; b++) {
        const q = b * 4;
        const sx = now[q]!,
          sy = now[q + 1]!,
          sz = now[q + 2]!;
        const R = now[q + 3]! + SKIN;
        const x1 = cx - sx,
          y1 = cy - sy,
          z1 = cz - sz;
        // Where it was, seen from the sphere, which may have moved since.
        const x0 = sweep ? at[k]! - before[q]! : x1,
          y0 = sweep ? at[k + 1]! - before[q + 1]! : y1,
          z0 = sweep ? at[k + 2]! - before[q + 2]! : z1;
        const mx = x1 - x0,
          my = y1 - y0,
          mz = z1 - z0;
        const d2 = mx * mx + my * my + mz * mz;
        const e2 = x1 * x1 + y1 * y1 + z1 * z1;
        // (R + d)^2 is never more than 2(R^2 + d^2), so this needs no square root.
        if (e2 >= R * R && (e2 > 2 * (R * R + d2) || d2 === 0)) continue;
        const along = x0 * mx + y0 * my + z0 * mz;
        const u = d2 > 0 ? Math.min(1, Math.max(0, -along / d2)) : 1;
        if ((x0 + mx * u) ** 2 + (y0 + my * u) ** 2 + (z0 + mz * u) ** 2 >= R * R) continue;
        const outside = x0 * x0 + y0 * y0 + z0 * z0 - R * R;
        let enter = 1;
        let nx = x1,
          ny = y1,
          nz = z1;
        if (sweep && outside >= -1e-5 && d2 > 0) {
          enter = Math.max(
            0,
            (-along - Math.sqrt(Math.max(0, along * along - d2 * Math.max(0, outside)))) / d2,
          );
          nx = x0 + mx * enter;
          ny = y0 + my * enter;
          nz = z0 + mz * enter;
        }
        let l = Math.sqrt(nx * nx + ny * ny + nz * nz) || 1;
        nx /= l;
        ny /= l;
        nz /= l;
        // The place on the sphere it would like, then the nearest one exactly a segment from its parent.
        let tx = sx + nx * R,
          ty = sy + ny * R,
          tz = sz + nz * R;
        const ex = sx - px,
          ey = sy - py,
          ez = sz - pz;
        const D = Math.sqrt(ex * ex + ey * ey + ez * ez);
        const a = D > 0 ? (length * length + D * D - R * R) / (2 * D) : 0;
        if (D > 0 && Math.abs(a) < length) {
          const h = Math.sqrt(length * length - a * a);
          const ux = ex / D,
            uy = ey / D,
            uz = ez / D;
          const mX = px + ux * a,
            mY = py + uy * a,
            mZ = pz + uz * a;
          let wx = tx - mX,
            wy = ty - mY,
            wz = tz - mZ;
          const dot = wx * ux + wy * uy + wz * uz;
          wx -= ux * dot;
          wy -= uy * dot;
          wz -= uz * dot;
          l = h / (Math.sqrt(wx * wx + wy * wy + wz * wz) || 1);
          tx = mX + wx * l;
          ty = mY + wy * l;
          tz = mZ + wz * l;
        } else {
          // Out of one segment's reach: lean towards that place as far as the segment goes.
          const wx = tx - px,
            wy = ty - py,
            wz = tz - pz;
          l = length / (Math.sqrt(wx * wx + wy * wy + wz * wz) || 1);
          tx = px + wx * l;
          ty = py + wy * l;
          tz = pz + wz * l;
        }
        const speed = sweep ? -(mx * nx + my * ny + mz * nz) / step : 0;
        contact |= 1 << b;
        if (b < soft && speed > 0.5 && !(was & (1 << b)) && touching.found < CONTACTS) {
          const c = touching.found++ * CONTACT;
          contacts[c] = b;
          contacts[c + 1] = tail;
          contacts[c + 2] = speed;
          contacts[c + 3] = enter * step;
          contacts[c + 4] = tx;
          contacts[c + 5] = ty;
          contacts[c + 6] = tz;
          contacts[c + 7] = mx / step;
          contacts[c + 8] = my / step;
          contacts[c + 9] = mz / step;
        }
        cx = tx;
        cy = ty;
        cz = tz;
        touch[k] = nx;
        touch[k + 1] = ny;
        touch[k + 2] = nz;
        moved = true;
      }
      held[i] = contact;
      const height = top.y + SKIN + lift;
      if (cy < height && (sweep ? at[k + 1]! : cy) > top.y - 0.05 && onTable(world, cx, cz)) {
        const fall = height - py;
        if (fall <= -length) {
          // The table is out of this segment's reach: it hangs straight down towards it.
          cx = px;
          cz = pz;
          cy = py - length;
        } else {
          const flat = Math.hypot(cx - px, cz - pz);
          if (fall < length && flat > 1e-6) {
            const reach = Math.sqrt(length * length - fall * fall) / flat;
            cx = px + (cx - px) * reach;
            cz = pz + (cz - pz) * reach;
          }
          cy = height;
        }
        touch[k] = 0;
        touch[k + 1] = 1;
        touch[k + 2] = 0;
        moved = true;
      }
      if (moved) {
        // Exact length whatever pushed it: a tail never stretches.
        const l = length / (Math.sqrt((cx - px) ** 2 + (cy - py) ** 2 + (cz - pz) ** 2) || 1);
        cx = px + (cx - px) * l;
        cy = py + (cy - py) * l;
        cz = pz + (cz - pz) * l;
        at[k] = cx;
        at[k + 1] = cy;
        at[k + 2] = cz;
      }
      return moved;
    },
  };
  return touching;
}
