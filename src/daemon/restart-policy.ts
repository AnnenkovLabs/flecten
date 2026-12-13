/** Waits between automatic restarts of a runtime that keeps dying. */
export const RESTART_DELAYS_MS: readonly number[] = [1_000, 2_000, 4_000, 8_000, 15_000];

/**
 * Brings back a runtime nobody asked to stop. Each failure in a row waits longer; once the
 * delays are used up the runtime stays down until a command asks for it, so a build that
 * cannot start does not spin forever.
 */
export class RestartPolicy {
  readonly #delays: readonly number[];
  #failures = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(delays: readonly number[] = RESTART_DELAYS_MS) {
    this.#delays = delays;
  }

  /** Plans `restart` after the next delay. False when the attempts are used up. */
  schedule(restart: () => void): boolean {
    const delay = this.#delays[this.#failures];
    if (delay === undefined) return false;
    this.#failures += 1;
    clearTimeout(this.#timer);
    this.#timer = setTimeout(restart, delay);
    this.#timer.unref?.();
    return true;
  }

  /** The runtime came up: the next failure starts from the shortest delay again. */
  recovered(): void {
    this.#failures = 0;
  }

  /** Drops a planned restart, because the runtime starts or stops for another reason. */
  cancel(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
  }
}
