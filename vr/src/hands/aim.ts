import { Vector3 } from "three";
import type { Hand } from "../contracts";

/** Degrees the hand may move with a trigger half pulled before the aim follows again. */
const SLIP = 4;
const REST = 0.12;
const BEGIN = 0.15;

/** The one-euro filter on a point: steady while it is slow, immediate when it is fast. */
function createFilter(still: number, quickens: number) {
  const value = new Vector3();
  const raw = new Vector3();
  let speed = 0;
  const alpha = (cutoff: number, dt: number) => 1 / (1 + 1 / (2 * Math.PI * cutoff * dt));
  return {
    value,
    reset(at: Vector3): void {
      value.copy(at);
      raw.copy(at);
      speed = 0;
    },
    update(at: Vector3, dt: number): void {
      if (dt <= 0) return;
      speed += (raw.distanceTo(at) / dt - speed) * alpha(4, dt);
      raw.copy(at);
      value.lerp(at, alpha(still + quickens * speed, dt));
    },
  };
}

export interface Aim {
  /** Where the laser starts and which way it goes, without the tremor. */
  origin: Vector3;
  direction: Vector3;
  update(hand: Hand, dt: number): void;
  /** Keeps pointing at this world point, or along the present direction, until release or a real move. */
  lock(at: Vector3 | undefined): void;
  reset(): void;
}

export function createAim(): Aim {
  const where = createFilter(2, 40);
  const way = createFilter(1.5, 12);
  const origin = new Vector3();
  const direction = new Vector3();
  const point = new Vector3();
  let onPoint = false;
  const from = new Vector3();
  const held = new Vector3();
  const at = new Vector3();
  const toward = new Vector3();
  let fresh = true;
  let above = false;
  let frozen = false;
  let armed = false;
  return {
    origin,
    direction,
    update(hand, dt) {
      at.setFromMatrixPosition(hand.ray);
      toward.set(0, 0, -1).transformDirection(hand.ray);
      if (fresh) {
        where.reset(at);
        way.reset(toward);
        fresh = above = frozen = false;
      }
      where.update(at, dt);
      way.update(toward, dt);
      origin.copy(where.value);
      direction.copy(way.value).normalize();
      const pulling = hand.squeeze > (above ? REST : BEGIN);
      // `lock` is asked for once, on the frame the trigger begins to move.
      armed = pulling && !above;
      above = pulling;
      if (frozen && (!pulling || direction.angleTo(from) > (SLIP * Math.PI) / 180)) frozen = false;
      if (!frozen) return;
      if (onPoint) direction.copy(point).sub(origin).normalize();
      else direction.copy(held);
    },
    lock(target) {
      if (!armed) return;
      armed = false;
      frozen = true;
      from.copy(direction);
      held.copy(direction);
      onPoint = target !== undefined;
      if (target) point.copy(target);
    },
    reset() {
      fresh = true;
    },
  };
}
