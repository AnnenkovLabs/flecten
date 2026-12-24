// The shape of a cube: a rounded box, the last trace of a wrapped present being the ribbon drawn on it.
import { type Quaternion, Vector3 } from "three";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";

/** Edge of a cube. */
export const SIZE = 0.4;

export const presentSource = (): RoundedBoxGeometry =>
  new RoundedBoxGeometry(SIZE, SIZE, SIZE, 3, 0.055);

/** The kept side of a cut: normal.p >= offset, in the thing's own space. Offset -1 keeps all of it. */
export type Slice = readonly [number, number, number, number];

const corner = new Vector3();
const normal = new Vector3();

/** How far a box of half sizes `half`, cut along `slice`, reaches below its middle. */
export function boxReach(turn: Quaternion, slice: Slice, half: Vector3): number {
  normal.set(slice[0], slice[1], slice[2]);
  let low = 0;
  for (let i = 0; i < 8; i++) {
    corner.set(i & 1 ? half.x : -half.x, i & 2 ? half.y : -half.y, i & 4 ? half.z : -half.z);
    const out = corner.dot(normal) - slice[3];
    // A corner that was cut away: its place is taken by the cut face.
    if (out < 0) corner.addScaledVector(normal, -out);
    low = Math.min(low, corner.applyQuaternion(turn).y);
  }
  return -low;
}
