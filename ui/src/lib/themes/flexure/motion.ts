import { reducedMotion } from "../../media.svelte";

/** A value that swings to its target: `v` where it is, `d` how fast it moves, `to` where it goes. */
export interface Spring {
  v: number;
  d: number;
  to: number;
}

export const spring = (value: number): Spring => ({ v: value, d: 0, to: value });

const MAX_STEP = 0.008;

/** Moves the spring by `dt` seconds. Returns whether it still moves. */
export function step(s: Spring, dt: number, stiffness: number, damping: number): boolean {
  if (reducedMotion.current) {
    s.v = s.to;
    s.d = 0;
    return false;
  }
  const count = Math.ceil(dt / MAX_STEP);
  const h = dt / count;
  for (let i = 0; i < count; i += 1) {
    s.d += ((s.to - s.v) * stiffness - s.d * damping) * h;
    s.v += s.d * h;
  }
  if (Math.abs(s.to - s.v) < 0.002 && Math.abs(s.d) < 0.01) {
    s.v = s.to;
    s.d = 0;
    return false;
  }
  return true;
}

/** Draws one frame. Returns whether it needs the next one. */
export type Frame = (dt: number, seconds: number) => boolean;

/** One clock for everything the theme paints. It stands still while nothing moves. */
class Clock {
  #frames = new Set<Frame>();
  #request = 0;
  #last = 0;

  add(frame: Frame): void {
    this.#frames.add(frame);
    this.wake();
  }

  remove(frame: Frame): void {
    this.#frames.delete(frame);
  }

  wake = (): void => {
    if (!this.#request && this.#frames.size > 0) this.#request = requestAnimationFrame(this.#tick);
  };

  #tick = (ms: number): void => {
    this.#request = 0;
    const dt = Math.min(0.12, (ms - this.#last) / 1000 || 0.016);
    this.#last = ms;
    let busy = false;
    for (const frame of this.#frames) busy = frame(dt, ms / 1000) || busy;
    if (busy) this.wake();
    else this.#last = 0;
  };
}

export const clock = new Clock();
