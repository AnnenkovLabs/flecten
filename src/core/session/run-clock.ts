import limit from "../../../prompts/time/limit.md" with { type: "text" };
import overdue from "../../../prompts/time/overdue.md" with { type: "text" };
import sprint from "../../../prompts/time/sprint.md" with { type: "text" };
import stop from "../../../prompts/time/stop.md" with { type: "text" };
import target from "../../../prompts/time/target.md" with { type: "text" };
import { durationText, localDateTime } from "../../util/local-time";
import { REASONING_EFFORTS, type ReasoningEffort } from "../types/reasoning";
import type { BudgetLimits } from "./budget";

/** `mode` is the pace. `seconds` is a target for a sprint and a limit at the standard pace. */
export type Pace = { mode?: "standard" | "sprint" | undefined; seconds?: number | undefined };

function duration(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m${seconds % 60}s`;
  return `${Math.floor(minutes / 60)}h${minutes % 60}m`;
}

/**
 * One monotonic clock for a run. A Worker assignment keeps the same clock through review
 * revisions and recovery; every other run starts its own.
 *
 * A sprint aims at its time and keeps working past it, because half a result is slower than a
 * late one. Standard time and the configured ceiling stop the run.
 */
export class RunClock {
  readonly mode: "standard" | "sprint";
  readonly #start: number;
  readonly #target: number | undefined;
  readonly #stop: number | undefined;

  constructor(
    pace: Pace,
    ceiling?: number,
    private readonly now = () => performance.now(),
  ) {
    this.#start = now();
    this.mode = pace.mode ?? "standard";
    const seconds = pace.seconds ?? (this.mode === "sprint" ? 120 : undefined);
    this.#target = seconds === undefined ? ceiling : Math.min(seconds * 1000, ceiling ?? Infinity);
    this.#stop = this.mode === "sprint" ? ceiling : this.#target;
  }

  /** `leftMs` runs down to the target or the stop, `overMs` counts how late a sprint is. */
  view() {
    const elapsedMs = Math.max(0, Math.floor(this.now() - this.#start));
    const leftMs = this.#target === undefined ? undefined : Math.max(0, this.#target - elapsedMs);
    const overMs = this.#target === undefined ? 0 : Math.max(0, elapsedMs - this.#target);
    return { mode: this.mode, elapsedMs, leftMs, ...(overMs > 0 ? { overMs } : {}) };
  }

  /** Time until the runtime ends the work; nothing when it never does. */
  stopMs(): number | undefined {
    return this.#stop === undefined ? undefined : Math.max(0, this.#stop - this.view().elapsedMs);
  }

  limits(base: BudgetLimits = {}): BudgetLimits {
    const stopMs = this.stopMs();
    return stopMs === undefined
      ? base
      : {
          ...base,
          maxWallClockMs: Math.min(stopMs, base.maxWallClockMs ?? Infinity),
        };
  }

  /** A child shares the pace, the target and the stop of its parent. */
  child(): RunClock {
    const { leftMs } = this.view();
    return new RunClock(
      { mode: this.mode, ...(leftMs === undefined ? {} : { seconds: leftMs / 1000 }) },
      this.stopMs(),
      this.now,
    );
  }

  /** What the time asks of the model; nothing when the run has no target and no stop. */
  brief(): string | undefined {
    const { leftMs } = this.view();
    if (leftMs === undefined) return undefined;
    const fill = (template: string, ms: number) =>
      template
        .trim()
        .replace("{{duration}}", durationText(Math.ceil(ms / 1000) * 1000))
        .replace("{{deadline}}", localDateTime(Date.now() + ms));
    if (this.mode !== "sprint") return fill(limit, leftMs);
    const stopMs = this.stopMs();
    const text = sprint
      .trim()
      .replace("{{target}}", leftMs > 0 ? fill(target, leftMs) : overdue.trim());
    return stopMs === undefined ? text : `${text}\n\n${fill(stop, stopMs)}`;
  }

  effort(
    base: ReasoningEffort | undefined,
    levels: readonly ReasoningEffort[] = REASONING_EFFORTS,
  ) {
    if (!base || this.mode !== "sprint") return base;
    return (
      REASONING_EFFORTS.slice(0, REASONING_EFFORTS.indexOf(base))
        .filter((level) => levels.includes(level))
        .at(-1) ?? base
    );
  }

  stamp(): string {
    const { elapsedMs, leftMs, overMs } = this.view();
    const left = leftMs === undefined ? "unlimited" : duration(Math.ceil(leftMs / 1000));
    const over = overMs === undefined ? "" : `, over=${duration(Math.floor(overMs / 1000))}`;
    return `[time: now=${localDateTime()}, elapsed=${duration(Math.floor(elapsedMs / 1000))}, left=${left}${over}, mode=${this.mode}]`;
  }
}
