/** Separate durations for productive turns and reported items. Only the latter have an ETA. */
export class StepPace {
  readonly #samples: number[] = [];

  record(durationMs: number, units = 1): void {
    if (durationMs <= 0 || units <= 0) return;
    this.#samples.push(durationMs / units);
    if (this.#samples.length > 9) this.#samples.shift();
  }

  typical(): number {
    const sorted = [...this.#samples].sort((left, right) => left - right);
    const median = sorted[Math.floor(sorted.length / 2)] ?? 20_000;
    return Math.min(600_000, Math.max(2_000, median));
  }

  eta(remaining: number, elapsed: number): { lowMs: number; highMs: number } | undefined {
    const recent = this.#samples.slice(-5);
    if (recent.length < 2 || remaining <= 0) return undefined;
    const project = (ms: number) => Math.round((remaining - 1) * ms + Math.max(0, ms - elapsed));
    const highMs = project(Math.max(...recent));
    return highMs > 0 ? { lowMs: project(Math.min(...recent)), highMs } : undefined;
  }
}
