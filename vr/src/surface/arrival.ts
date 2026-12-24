import type { Object3D } from "three";

const SECONDS = 0.35;
const DROP = 0.07;

/** 0 to 1 with a small overshoot before it settles. */
export const settle = (t: number): number => 1 + 2.4 * (t - 1) ** 3 + 1.4 * (t - 1) ** 2;

export interface Arrival {
  show(): void;
  hide(): void;
  update(dt: number): void;
}

/** Surfaces rise from the table and go back the same way, never pop. Set the object's place first. */
export function createArrival(object: Object3D): Arrival {
  let t = 0;
  let to = 0;
  let home = object.position.y;
  object.visible = false;
  return {
    show() {
      if (to === 1) return;
      if (t === 0) home = object.position.y;
      to = 1;
      object.visible = true;
    },
    hide() {
      to = 0;
    },
    update(dt) {
      if (t === to) return;
      t = to > t ? Math.min(1, t + dt / SECONDS) : Math.max(0, t - dt / SECONDS);
      const k = settle(t);
      object.position.y = home - DROP * (1 - k);
      object.scale.setScalar(Math.max(0.001, 0.7 + 0.3 * k));
      if (t > 0) return;
      object.visible = false;
      object.position.y = home;
    },
  };
}
