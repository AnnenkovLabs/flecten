// The 25 WebXR hand joints as a poseable right hand, in wrist space: -z to the fingers, +y out of its back.
import { Vector3 } from "three";

/** Where each joint is and where its back looks; `fore` is where the wrist looks, against the forearm. */
export interface Pose {
  at: Vector3[];
  up: Vector3[];
  fore: Vector3;
}

export const createPose = (): Pose => ({
  at: Array.from({ length: 25 }, () => new Vector3()),
  up: Array.from({ length: 25 }, () => new Vector3(0, 1, 0)),
  fore: new Vector3(0, 0, -1),
});

/** Thumb first, then index to little finger. Each starts at the wrist, joint 0. */
export const CHAINS = [
  [0, 1, 2, 3, 4],
  [0, 5, 6, 7, 8, 9],
  [0, 10, 11, 12, 13, 14],
  [0, 15, 16, 17, 18, 19],
  [0, 20, 21, 22, 23, 24],
];

/** The joint a bone points at; none for the wrist and the tips. */
export const CHILD = Array.from({ length: 25 }, (_, i) => {
  const chain = CHAINS.find((one) => one.indexOf(i) > 0);
  return chain?.[chain.indexOf(i) + 1];
});

/** How thick the glove is at each joint. */
export const RADII = [
  0.03,
  ...[0.022, 0.0172, 0.016, 0.0152],
  ...[0.019, 0.015, 0.0143, 0.0137, 0.0132],
  ...[0.019, 0.015, 0.0144, 0.0138, 0.0133],
  ...[0.0185, 0.0146, 0.014, 0.0135, 0.013],
  ...[0.017, 0.0133, 0.0127, 0.0123, 0.012],
];

const THUMB = [0.034, 0.025, 0.019];
export const LENGTHS = [
  [0.034, 0.022, 0.02],
  [0.038, 0.024, 0.02],
  [0.035, 0.023, 0.019],
  [0.028, 0.017, 0.018],
];

/** The roots of the metacarpals, thumb first. */
export const ROOTS = [
  new Vector3(-0.024, -0.008, -0.022),
  new Vector3(-0.012, 0, -0.014),
  new Vector3(-0.002, 0, -0.015),
  new Vector3(0.008, 0, -0.014),
  new Vector3(0.017, -0.002, -0.013),
];

const palmward = new Vector3();
const along = new Vector3();

/** Finger 0 (index) to 3 from its knuckle: along `forward`, each joint bent `angles` further to the palm. */
export function finger(
  pose: Pose,
  which: number,
  knuckle: Vector3,
  forward: Vector3,
  angles: readonly number[],
): void {
  const chain = CHAINS[which + 1]!;
  pose.at[chain[1]!]!.copy(ROOTS[which + 1]!);
  pose.up[chain[1]!]!.set(0, 1, 0);
  pose.at[chain[2]!]!.copy(knuckle);
  palmward.set(0, -1, 0).addScaledVector(forward, forward.y).normalize();
  let bent = 0;
  for (let i = 0; i < 3; i++) {
    bent += angles[i]!;
    const cos = Math.cos(bent),
      sin = Math.sin(bent);
    along.copy(forward).multiplyScalar(cos).addScaledVector(palmward, sin);
    pose.up[chain[i + 2]!]!.copy(forward).multiplyScalar(sin).addScaledVector(palmward, -cos);
    pose.at[chain[i + 3]!]!.copy(pose.at[chain[i + 2]!]!).addScaledVector(
      along,
      LENGTHS[which]![i]!,
    );
  }
  pose.up[chain[5]!]!.copy(pose.up[chain[4]!]!);
}

/** The thumb along three directions, its nail looking `up`. */
export function thumb(pose: Pose, directions: readonly Vector3[], up: Vector3): void {
  pose.at[1]!.copy(ROOTS[0]!);
  for (let i = 0; i < 3; i++) {
    along.copy(directions[i]!).normalize();
    pose.at[i + 2]!.copy(pose.at[i + 1]!).addScaledVector(along, THUMB[i]!);
  }
  for (let i = 1; i <= 4; i++) pose.up[i]!.copy(up).normalize();
}

/** Open and spread, so the fingers stay apart in the mesh: what the glove is sewn on. */
export const REST = createPose();
thumb(
  REST,
  [new Vector3(-0.75, -0.1, -0.65), new Vector3(-0.6, 0, -0.8), new Vector3(-0.45, 0, -0.9)],
  new Vector3(-0.75, 0.65, 0),
);
for (const [which, x, y, z, spread] of [
  [0, -0.031, 0.004, -0.09, -9],
  [1, -0.002, 0.005, -0.094, 0],
  [2, 0.027, 0.003, -0.09, 9],
  [3, 0.053, -0.001, -0.08, 19],
] as const) {
  const angle = (spread * Math.PI) / 180;
  finger(
    REST,
    which,
    new Vector3(x, y, z),
    new Vector3(Math.sin(angle), 0, -Math.cos(angle)),
    [0, 0, 0],
  );
}
