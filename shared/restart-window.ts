export const RESTART_DELAYS_MS: readonly number[] = [1_000, 2_000, 4_000, 8_000, 15_000];
const STABLE_MS = 30_000;

/** A process that says hello and immediately crashes must not refill its retry budget. */
export class RestartWindow {
  #failures = 0;
  #readyAt: number | undefined;

  constructor(
    private readonly delays: readonly number[] = RESTART_DELAYS_MS,
    private readonly now: () => number = () => performance.now(),
  ) {}

  ready(): void {
    this.#readyAt ??= this.now();
  }

  next(): number | undefined {
    if (this.#readyAt !== undefined && this.now() - this.#readyAt >= STABLE_MS) this.#failures = 0;
    this.#readyAt = undefined;
    const delay = this.delays[this.#failures];
    if (delay !== undefined) this.#failures += 1;
    return delay;
  }
}
