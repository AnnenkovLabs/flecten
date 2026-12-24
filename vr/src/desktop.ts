import type { PerspectiveCamera } from "three";
import { TABLE } from "./room/layout";

/** Without a headset: the seated view, with a slow look that follows the mouse. */
export function createDesktopLook(camera: PerspectiveCamera): {
  reset(): void;
  update(dt: number): void;
} {
  let x = 0;
  let y = 0;
  let yaw = 0;
  let pitch = 0;
  window.addEventListener("pointermove", (event) => {
    x = (event.clientX / innerWidth) * 2 - 1;
    y = (event.clientY / innerHeight) * 2 - 1;
  });
  const reset = (): void => {
    camera.position.set(0, 1.15, TABLE.z + TABLE.halfD + 0.65);
    camera.rotation.set(-0.06, 0, 0, "YXZ");
    camera.fov = 62;
    camera.aspect = innerWidth / innerHeight;
    camera.updateProjectionMatrix();
  };
  reset();
  return {
    reset,
    update(dt) {
      const ease = Math.min(1, dt * 2.5);
      yaw += (-x * 0.6 - yaw) * ease;
      pitch += (-y * 0.35 - pitch) * ease;
      camera.rotation.set(-0.06 + pitch, yaw, 0, "YXZ");
    },
  };
}
