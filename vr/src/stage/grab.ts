import * as THREE from "three";
import type { Frame, Hand } from "../contracts";
import type { Sheet } from "./sheets";

const PULL = 0.38;
const LET_GO = 0.4;

/** The person takes a sheet with the laser, brings it closer, and it returns when let go. */
export function createGrab(anchor: THREE.Object3D) {
  const holding = new Map<Hand, { sheet: Sheet; distance: number }>();
  const eye = new THREE.Vector3();
  const from = new THREE.Vector3();
  const aim = new THREE.Matrix4();
  const up = new THREE.Vector3(0, 1, 0);

  return {
    /** The press of this hand landed on the stage: whatever sheet is under it comes along. */
    take(hand: Hand, raycaster: THREE.Raycaster, sheets: Iterable<Sheet>): void {
      let best: { sheet: Sheet; distance: number } | undefined;
      for (const sheet of sheets) {
        if (!sheet.surface.object.visible || sheet.kind === "lift" || sheet.held) continue;
        const [hit] = raycaster.intersectObject(sheet.surface.face);
        if (hit && (!best || hit.distance < best.distance))
          best = { sheet, distance: hit.distance };
      }
      if (!best) return;
      holding.set(hand, best);
      best.sheet.held = { position: new THREE.Vector3(), quaternion: new THREE.Quaternion() };
      hand.haptic(0.5, 20);
    },
    update(frame: Frame): void {
      for (const [hand, hold] of holding) {
        const held = hold.sheet.held;
        if (!held || !hand.active || hand.squeeze < LET_GO) {
          hold.sheet.held = undefined;
          holding.delete(hand);
          continue;
        }
        // It comes along the ray to reading distance.
        from.setFromMatrixPosition(hand.ray);
        held.position
          .set(0, 0, -1)
          .transformDirection(hand.ray)
          .multiplyScalar(Math.min(hold.distance, PULL))
          .add(from);
        eye.copy(frame.head.position);
        held.quaternion.setFromRotationMatrix(aim.lookAt(eye, held.position, up));
        anchor.worldToLocal(held.position);
      }
    },
  };
}
