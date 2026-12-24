import type { Vector3 } from "three";

/** The cheat: one hand above the head circling three times, like swinging a lasso. */
const ABOVE = 0.1;
const RADIUS = 0.12;
const TURNS = 3 * Math.PI * 2;
const WINDOW = 4;
/** How far back a hand may wobble before it counts as changing direction, radians. */
const BACK = 0.5;
const SAMPLES = 1024;

export interface Gesture {
  /** `hand` is undefined when it is not tracked. True once, when the third circle closes. */
  update(time: number, head: Vector3, hand: Vector3 | undefined): boolean;
}

export function createGesture(): Gesture {
  // The turned angle over the last seconds, as a ring of (time, angle).
  const times = new Float64Array(SAMPLES);
  const angles = new Float64Array(SAMPLES);
  let first = 0;
  let count = 0;
  let last: number | undefined;
  let total = 0;
  let furthest = 0;
  let way = 0;

  const reset = (): void => {
    first = count = total = furthest = way = 0;
    last = undefined;
  };

  return {
    update(time, head, hand) {
      if (!hand || hand.y < head.y + ABOVE) {
        reset();
        return false;
      }
      const x = hand.x - head.x,
        z = hand.z - head.z;
      if (Math.hypot(x, z) < RADIUS) {
        reset();
        return false;
      }
      const angle = Math.atan2(z, x);
      if (last !== undefined) total += Math.atan2(Math.sin(angle - last), Math.cos(angle - last));
      last = angle;
      if (way === 0 && Math.abs(total) > BACK) way = Math.sign(total);
      if (way !== 0) {
        if ((total - furthest) * way > 0) furthest = total;
        else if ((furthest - total) * way > BACK) {
          reset();
          return false;
        }
      }
      const at = (first + count) % SAMPLES;
      times[at] = time;
      angles[at] = total;
      if (count < SAMPLES) count++;
      else first = (first + 1) % SAMPLES;
      while (count > 1 && time - times[first]! > WINDOW) {
        first = (first + 1) % SAMPLES;
        count--;
      }
      if (Math.abs(total - angles[first]!) < TURNS) return false;
      reset();
      return true;
    },
  };
}
