import type { Matrix4 } from "three";
import type { Pose } from "../sim";

/** The handle's pose from a scripted controller, as the product takes it from the grip. */
export function poseFromGrip(grip: Matrix4, pose: Pose): void {
  const e = grip.elements;
  pose.ax = -e[8]!;
  pose.ay = -e[9]!;
  pose.az = -e[10]!;
  pose.sx = e[0]!;
  pose.sy = e[1]!;
  pose.sz = e[2]!;
  pose.x = e[12]! - pose.ax * 0.06;
  pose.y = e[13]! - pose.ay * 0.06;
  pose.z = e[14]! - pose.az * 0.06;
}
