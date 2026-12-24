// The deck's low rope on its posts.
import {
  type BufferGeometry,
  CatmullRomCurve3,
  CylinderGeometry,
  SphereGeometry,
  TubeGeometry,
  Vector3,
} from "three";
import { DECK } from "./deck";
import { painted } from "./paint";

/** The rope's posts, in degrees from straight ahead: open in the middle where the track leaves. */
export const ROPE = [34, 60, 86];
export const HIGH = 0.4;

function hung(
  from: Vector3,
  to: Vector3,
  sag: number,
  radius: number,
  colour: number,
): BufferGeometry {
  const points = Array.from({ length: 9 }, (_, i) => {
    const u = i / 8;
    const at = new Vector3().lerpVectors(from, to, u);
    at.y -= Math.sin(Math.PI * u) * sag;
    return at;
  });
  return painted(new TubeGeometry(new CatmullRomCurve3(points), 8, radius, 4), colour);
}

function post(into: BufferGeometry[], x: number, z: number, high: number, radius: number): void {
  into.push(
    painted(
      new CylinderGeometry(radius * 0.85, radius, high, 7, 1, true).translate(
        x,
        high / 2 - 0.04,
        z,
      ),
      0x6b4a3a,
    ),
    painted(
      new SphereGeometry(radius * 1.35, 7, 3, 0, Math.PI * 2, 0, Math.PI / 2)
        .scale(1, 0.75, 1)
        .translate(x, high - 0.045, z),
      0xc9d6f6,
    ),
  );
}

export function woodwork(): BufferGeometry[] {
  const parts: BufferGeometry[] = [];
  for (const side of [-1, 1]) {
    let before: Vector3 | undefined;
    for (const degrees of ROPE) {
      const a = (side * degrees * Math.PI) / 180;
      const x = Math.sin(a) * (DECK - 0.08);
      const z = -Math.cos(a) * (DECK - 0.08);
      post(parts, x, z, HIGH, 0.03);
      const top = new Vector3(x, HIGH - 0.09, z);
      if (before) parts.push(hung(before, top, 0.09, 0.013, 0xb08a62));
      before = top;
    }
  }
  return parts;
}
