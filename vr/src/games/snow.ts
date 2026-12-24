// What a sword or a hand can pass into or run against: the walls of packed snow that come down the
// track, the banks and the slope, and the posts and ropes on the deck.
import { Vector3 } from "three";
import { DECK } from "./arena/deck";
import { HIGH, ROPE } from "./arena/garland";
import { surface } from "./ground";

const BOXES = 12;

/** The posts and ropes on the deck, the one thing near enough to hit, in the arena's own space. */
export function railing(): Array<{ a: Vector3; b: Vector3; radius: number; post: boolean }> {
  const parts: ReturnType<typeof railing> = [];
  for (const side of [-1, 1]) {
    let before: Vector3 | undefined;
    for (const degrees of ROPE) {
      const turn = (side * degrees * Math.PI) / 180;
      const x = Math.sin(turn) * (DECK - 0.08);
      const z = -Math.cos(turn) * (DECK - 0.08);
      parts.push({
        a: new Vector3(x, -0.04, z),
        b: new Vector3(x, HIGH - 0.02, z),
        radius: 0.036,
        post: true,
      });
      const top = new Vector3(x, HIGH - 0.09, z);
      if (before) {
        const low = new Vector3().lerpVectors(before, top, 0.5);
        low.y -= 0.09;
        parts.push({ a: before, b: low, radius: 0.013, post: false });
        parts.push({ a: low, b: top, radius: 0.013, post: false });
      }
      before = top;
    }
  }
  return parts;
}

export interface Snow {
  /** A wall or beam standing there this frame, by its middle and size. */
  box(x: number, y: number, z: number, w: number, h: number, d: number): void;
  /** True when `p` is in the snow; it is then moved out to the nearest face, where the puff is seen. */
  inside(p: Vector3): boolean;
  /** Forgets this frame's walls. */
  reset(): void;
}

export function createSnow(origin: Vector3): Snow {
  const boxes = new Float32Array(BOXES * 6);
  let count = 0;

  const inside = (p: Vector3): boolean => {
    for (let i = 0; i < count * 6; i += 6) {
      let least = Number.POSITIVE_INFINITY;
      let axis = 0;
      let out = 0;
      for (let k = 0; k < 3; k++) {
        const from = p.getComponent(k) - boxes[i + k]!;
        const depth = boxes[i + 3 + k]! / 2 - Math.abs(from);
        if (depth >= least) continue;
        least = depth;
        axis = k;
        out = boxes[i + k]! + (Math.sign(from) || 1) * (boxes[i + 3 + k]! / 2 + 0.03);
      }
      if (least <= 0) continue;
      p.setComponent(axis, out);
      return true;
    }
    const { y, matter } = surface(p.x - origin.x, p.z - origin.z);
    if (matter !== "snow" || p.y >= y) return false;
    p.y = y + 0.04;
    return true;
  };

  return {
    box(x, y, z, w, h, d) {
      if (count >= BOXES) return;
      const i = count++ * 6;
      boxes[i] = x;
      boxes[i + 1] = y;
      boxes[i + 2] = z;
      boxes[i + 3] = w;
      boxes[i + 4] = h;
      boxes[i + 5] = d;
    },
    inside,
    reset() {
      count = 0;
    },
  };
}
