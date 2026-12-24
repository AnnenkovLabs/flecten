// What the glove does round a controller or a handle; a tracked hand is read straight off its joints.
import { Matrix4, type Object3D, Vector3 } from "three";
import { CHAINS, finger, LENGTHS, type Pose, RADII, REST, ROOTS, thumb } from "./rig";

const rad = (degrees: number) => (degrees * Math.PI) / 180;

// Knuckles of a hand that holds something: closer together than on the open glove.
const KNUCKLES = [
  new Vector3(-0.0265, 0.003, -0.09),
  new Vector3(-0.001, 0.004, -0.093),
  new Vector3(0.0235, 0.001, -0.089),
  new Vector3(0.046, -0.004, -0.08),
];

const x = new Vector3();
const y = new Vector3();
const z = new Vector3();
const inverse = new Matrix4();
const axis = new Vector3();
const palm = new Vector3();
const point = new Vector3();
const direction = new Vector3();
const thumbs = [new Vector3(), new Vector3(), new Vector3()];
const thumbUp = new Vector3();

/** Mirrors a right hand built in wrist space for the left, then moves it by `place`. */
function settle(pose: Pose, mirror: number, place: Matrix4): void {
  for (let i = 0; i < 25; i++) {
    const at = pose.at[i]!,
      up = pose.up[i]!;
    at.x *= mirror;
    up.x *= mirror;
    at.applyMatrix4(place);
    up.transformDirection(place);
  }
  pose.fore.x *= mirror;
  pose.fore.transformDirection(place);
}

/** The frame a hand is built in: its back towards `back`, its fingers along `forward`, its root at `at`. */
function placed(out: Matrix4, back: Vector3, forward: Vector3): Matrix4 {
  z.copy(forward).negate();
  y.copy(back).addScaledVector(z, -back.dot(z)).normalize();
  x.crossVectors(y, z);
  return out.makeBasis(x, y, z);
}

/**
 * Round a controller: the index straight along the ray and ending at `tip` (ray space), three fingers
 * curled round the grip's handle, the thumb on top. `squeeze` bends the index, `grab` closes the rest.
 */
export function controllerPose(
  out: Pose,
  side: 0 | 1,
  ray: Matrix4,
  grip: Matrix4,
  tip: Vector3,
  squeeze: number,
  grab: number,
): void {
  const mirror = side === 1 ? 1 : -1;
  // Where the handle runs, in ray space: towards the thumb.
  inverse.copy(ray).invert().multiply(grip);
  axis.set(0, 0, -1).transformDirection(inverse);
  // The palm lies between "straight round the handle" and where the index points.
  palm.set(0, 0, -1).addScaledVector(axis, axis.z).normalize();
  palm.multiplyScalar(0.3).z -= 0.7;
  placed(inverse, point.set(mirror, 1.7, 0), palm.normalize());
  // The index along the ray, seen from the palm, mirrored into the right hand it is built as.
  direction.set(-x.z * mirror, -y.z, -z.z);
  const bend = [rad(5), rad(11), rad(8)];
  // First unbent, to put the fingertip on the pressing point; the trigger then bends it from there.
  finger(out, 0, KNUCKLES[0]!, direction, bend);
  point.subVectors(out.at[9]!, out.at[8]!).setLength(RADII[9]!).add(out.at[9]!);
  point.x *= mirror;
  point.applyMatrix4(inverse).negate().add(tip);
  inverse.setPosition(point);
  finger(out, 0, KNUCKLES[0]!, direction, [
    bend[0]! + rad(10) * squeeze,
    bend[1]! + rad(26) * squeeze,
    bend[2]! + rad(18) * squeeze,
  ]);
  for (let i = 1; i < 4; i++) {
    finger(out, i, KNUCKLES[i]!, direction.set(0, 0, -1), [
      rad(48 + i * 3 + 14 * grab),
      rad(66 + 14 * grab),
      rad(36 + 10 * grab),
    ]);
  }
  thumbs[0]!.set(-0.52, -0.4, -0.75);
  thumbs[1]!.set(0.08 + 0.25 * grab, -0.36 - 0.1 * grab, -0.93);
  thumbs[2]!.set(0.34 + 0.25 * grab, -0.36 - 0.2 * grab, -0.87);
  thumb(out, thumbs, thumbUp.set(-0.75, 0.65, 0));
  out.at[0]!.set(0, 0, 0);
  out.up[0]!.set(0, 1, 0);
  // The forearm runs back and a little down.
  out.fore.set(0.45 * x.y * mirror, 0.45 * y.y, 0.45 * z.y - 1).normalize();
  settle(out, mirror, inverse.premultiply(ray));
}

/** The handle of a fist, in wrist space: across the palm just behind the knuckles. */
const HANDLE = new Vector3(0.006, -0.032, -0.068);
const ROUND = 0.031;

/** All fingers wrapped round the handle and the thumb closed over them. Built once, in wrist space. */
const FIST = (() => {
  const pose: Pose = {
    at: REST.at.map((one) => one.clone()),
    up: REST.up.map((one) => one.clone()),
    fore: new Vector3(),
  };
  CHAINS.slice(1).forEach((chain, which) => {
    const knuckle = KNUCKLES[which]!;
    pose.at[chain[1]!]!.copy(ROOTS[which + 1]!);
    pose.at[chain[2]!]!.copy(knuckle);
    const up = knuckle.y - HANDLE.y,
      ahead = HANDLE.z - knuckle.z;
    const reach = Math.hypot(up, ahead);
    let angle = Math.atan2(ahead, up);
    LENGTHS[which]!.forEach((length, i) => {
      // The first bone reaches from the knuckle onto the circle, the others are chords of it.
      const step =
        i === 0
          ? Math.acos((reach ** 2 + ROUND ** 2 - length ** 2) / (2 * reach * ROUND))
          : 2 * Math.asin(length / (2 * ROUND));
      const at = pose.at[chain[i + 3]!]!;
      angle += step;
      at.set(knuckle.x, HANDLE.y + ROUND * Math.cos(angle), HANDLE.z - ROUND * Math.sin(angle));
      const from = pose.at[chain[i + 2]!]!;
      pose.up[chain[i + 2]!]!.set(
        0,
        (from.y + at.y) / 2 - HANDLE.y,
        (from.z + at.z) / 2 - HANDLE.z,
      );
    });
    pose.up[chain[5]!]!.copy(pose.up[chain[4]!]!);
  });
  thumb(
    pose,
    [new Vector3(-0.2, -0.9, -0.4), new Vector3(0, -0.75, -0.65), new Vector3(0.25, -0.4, -0.88)],
    new Vector3(-0.85, -0.2, 0.45),
  );
  return pose;
})();

/** Closed round a handle through the grip's origin along `axis` (towards the thumb). World space. */
export function fistPose(
  out: Pose,
  side: 0 | 1,
  ray: Matrix4,
  grip: Matrix4,
  thumbEnd: Vector3,
): void {
  const mirror = side === 1 ? 1 : -1;
  // The back of the hand is out to the side; the thumb's side follows the handle.
  x.copy(thumbEnd).multiplyScalar(-mirror);
  y.set(mirror, 0, 0).transformDirection(ray);
  y.addScaledVector(x, -y.dot(x)).normalize();
  z.crossVectors(x, y);
  inverse.makeBasis(x, y, z);
  point
    .set(HANDLE.x * mirror, HANDLE.y, HANDLE.z)
    .applyMatrix4(inverse)
    .negate();
  inverse.setPosition(point.add(direction.setFromMatrixPosition(grip)));
  for (let i = 0; i < 25; i++) {
    out.at[i]!.copy(FIST.at[i]!);
    out.up[i]!.copy(FIST.up[i]!);
  }
  // The wrist leans towards the butt, as an arm that holds a rod does.
  out.fore.set(-0.45, 0, -1).normalize();
  settle(out, mirror, inverse);
}

const knuckles = new Vector3();
const apart = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];

/**
 * A tracked hand's joints, made room for the padding: the fingers stand a little further apart and every
 * tip joint sits inside its fingertip. Returns how big the hand is against the glove.
 */
export function trackedPose(out: Pose, joints: ReadonlyArray<Object3D | undefined>): number {
  for (let i = 0; i < 25; i++) {
    const joint = joints[i];
    if (!joint) continue;
    out.at[i]!.setFromMatrixPosition(joint.matrixWorld);
    out.up[i]!.setFromMatrixColumn(joint.matrixWorld, 1).normalize();
    if (i === 0) out.fore.setFromMatrixColumn(joint.matrixWorld, 2).negate().normalize();
  }
  const length = out.at[0]!.distanceTo(out.at[11]!) / REST.at[11]!.length();
  const size = Math.max(0.75, Math.min(1.25, length || 1));
  knuckles.copy(out.at[11]!);
  CHAINS.forEach((chain, which) => {
    const tip = chain[chain.length - 1]!;
    // The glove ends where the finger does, not a padding further.
    direction.subVectors(out.at[tip - 1]!, out.at[tip]!);
    const back = Math.min(RADII[tip]! * size, direction.length() * 0.8);
    out.at[tip]!.addScaledVector(direction.normalize(), back);
    if (which === 0) return;
    const aside = apart[which - 1]!.subVectors(out.at[chain[2]!]!, knuckles).multiplyScalar(0.25);
    out.at[chain[2]!]!.add(aside);
    out.at[chain[3]!]!.add(aside);
    // The index tip stays where it presses.
    out.at[chain[4]!]!.addScaledVector(aside, which === 1 ? 0.5 : 1);
    if (which > 1) out.at[tip]!.add(aside);
  });
  return size;
}

/** The thumb of a closing hand stays on the handle's side of a sword's guard, `limit` along it. */
export function clearGuard(pose: Pose, grip: Matrix4, thumbEnd: Vector3, limit: number): void {
  point.setFromMatrixPosition(grip);
  for (let i = 2; i <= 4; i++) {
    const at = pose.at[i]!;
    const over = direction.subVectors(at, point).dot(thumbEnd) - limit;
    if (over > 0) at.addScaledVector(thumbEnd, -over);
  }
}

/** `from` moved `k` of the way to `to`, into `from`. */
export function mix(from: Pose, to: Pose, k: number): Pose {
  for (let i = 0; i < 25; i++) {
    from.at[i]!.lerp(to.at[i]!, k);
    from.up[i]!.lerp(to.up[i]!, k);
  }
  from.fore.lerp(to.fore, k);
  return from;
}
