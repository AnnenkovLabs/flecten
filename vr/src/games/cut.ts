import { Quaternion, Vector3 } from "three";
import type { Sword } from "./blade";

export interface Cut {
  /** Cut plane in object space: normal.p = offset. */
  normal: Vector3;
  offset: number;
  /** World swing direction. */
  swing: Vector3;
  speed: number;
  /** Metres by which the blade passed the middle. */
  miss: number;
}

const a = new Vector3();
const b = new Vector3();
const along = new Vector3();
const back = new Quaternion();
const half = new Vector3();
const result: Cut = { normal: new Vector3(), offset: 0, swing: new Vector3(), speed: 0, miss: 0 };

/** Segment against a box of these half sizes. Returns the middle parameter inside it, or -1. */
function entry(from: Vector3, to: Vector3, size: Vector3): number {
  let low = 0;
  let high = 1;
  for (let axis = 0; axis < 3; axis++) {
    const start = from.getComponent(axis);
    const delta = to.getComponent(axis) - start;
    const reach = size.getComponent(axis);
    if (Math.abs(delta) < 1e-6) {
      if (Math.abs(start) > reach) return -1;
      continue;
    }
    const one = (-reach - start) / delta;
    const two = (reach - start) / delta;
    low = Math.max(low, Math.min(one, two));
    high = Math.min(high, Math.max(one, two));
    if (low > high) return -1;
  }
  return (low + high) / 2;
}

/** Swept test: the edge is stepped between its last and current pose, so a fast swing never skips an object. */
export function sweep(
  sword: Sword,
  position: Vector3,
  turn: Quaternion,
  size: number | Vector3,
  minSpeed: number,
): Cut | null {
  if (!sword.live || sword.speed < minSpeed) return null;
  if (position.distanceToSquared(sword.base) > 2.2) return null;
  if (typeof size === "number") half.setScalar(size);
  else half.copy(size);
  const reach = Math.min(half.x, half.y);
  const steps = Math.min(16, Math.ceil(sword.tip.distanceTo(sword.lastTip) / (reach * 0.7)) + 1);
  back.copy(turn).invert();
  for (let i = 0; i <= steps; i++) {
    const k = i / steps;
    a.lerpVectors(sword.lastBase, sword.base, k).sub(position).applyQuaternion(back);
    b.lerpVectors(sword.lastTip, sword.tip, k).sub(position).applyQuaternion(back);
    const t = entry(a, b, half);
    if (t < 0) continue;
    result.swing
      .subVectors(sword.tip, sword.lastTip)
      .add(along.subVectors(sword.base, sword.lastBase))
      .normalize();
    result.speed = sword.speed;
    along.subVectors(b, a).normalize();
    result.normal.copy(result.swing).applyQuaternion(back).cross(along);
    if (result.normal.lengthSq() < 0.05) continue;
    result.normal.normalize();
    const through = result.normal.dot(a.lerp(b, t));
    result.miss = Math.abs(through);
    result.offset = Math.max(-reach * 0.45, Math.min(reach * 0.45, through));
    return result;
  }
  return null;
}
