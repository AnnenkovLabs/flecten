import { RestartWindow } from "../../shared/restart-window";

export { RESTART_DELAYS_MS } from "../../shared/restart-window";

/**
 * Brings back a runtime nobody asked to stop. Each failure in a row waits longer; once the
 * delays are used up the runtime stays down until a command asks for it, so a build that
 * cannot start does not spin forever.
 */
export class RestartPolicy {
  readonly #window: RestartWindow;
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(delays?: readonly number[], now?: () => number) {
    this.#window = new RestartWindow(delays, now);
  }

  get pending(): boolean {
    return this.#timer !== undefined;
  }

  /** Plans `restart` after the next delay. False when the attempts are used up. */
  schedule(restart: () => void): boolean {
    const delay = this.#window.next();
    if (delay === undefined) return false;
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      this.#timer = undefined;
      restart();
    }, delay);
    this.#timer.unref?.();
    return true;
  }

  /** Starts measuring healthy uptime on the first status. */
  recovered(): void {
    this.#window.ready();
  }

  /** Drops a planned restart, because the runtime starts or stops for another reason. */
  cancel(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
  }
}
