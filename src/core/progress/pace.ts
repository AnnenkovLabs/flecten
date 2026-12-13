import type { TaskPhase } from "../../../shared/task-progress";

const KEPT = 9;
const SPREAD_WINDOW = 5;
const MIN_MS = 2_000;
const MAX_MS = 600_000;
// ponytail: step durations assumed before the task has finished a step of that phase. Replace
// with per-project history once finished tasks record their pace.
const PRIOR_MS: Record<TaskPhase, number> = { explore: 8_000, work: 45_000, verify: 20_000 };

/** How long finished units of each phase took in this task: the basis of the drift and the ETA. */
export class StepPace {
  readonly #samples: Record<TaskPhase, number[]> = { explore: [], work: [], verify: [] };

  record(phase: TaskPhase, durationMs: number, units = 1): void {
    if (durationMs <= 0 || units <= 0) return;
    const samples = this.#samples[phase];
    samples.push(durationMs / units);
    if (samples.length > KEPT) samples.shift();
  }

  /** Median of the recent units, or the prior while none has finished. */
  typical(phase: TaskPhase): number {
    const sorted = [...this.#samples[phase]].sort((left, right) => left - right);
    const median = sorted[Math.floor(sorted.length / 2)] ?? PRIOR_MS[phase];
    return Math.min(MAX_MS, Math.max(MIN_MS, median));
  }

  /** Fastest and slowest of the latest units; absent until two have finished. */
  spread(phase: TaskPhase): { fastestMs: number; slowestMs: number } | undefined {
    const recent = this.#samples[phase].slice(-SPREAD_WINDOW);
    if (recent.length < 2) return undefined;
    return { fastestMs: Math.min(...recent), slowestMs: Math.max(...recent) };
  }
}
