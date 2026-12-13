import sprint from "../../../prompts/worker-sprint.md" with { type: "text" };
import type { ToolResult } from "../types";
import { REASONING_EFFORTS, type ReasoningEffort } from "../types/reasoning";
import type { BudgetLimits } from "./budget";

export type Pace = { mode?: "standard" | "sprint" | undefined; seconds?: number | undefined };

function duration(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  return `${Math.floor(seconds / 60)}m${seconds % 60}s`;
}

/** One monotonic deadline for an assignment, including review revisions and recovery. */
export class WorkerClock {
  readonly mode: "standard" | "sprint";
  readonly #start: number;
  readonly #limit: number | undefined;

  constructor(
    pace: Pace,
    ceiling?: number,
    private readonly now = () => performance.now(),
  ) {
    this.#start = now();
    this.mode = pace.mode ?? (pace.seconds ? "sprint" : "standard");
    const seconds = pace.seconds ?? (this.mode === "sprint" ? 120 : undefined);
    this.#limit = seconds ? Math.min(seconds * 1000, ceiling ?? Infinity) : ceiling;
  }

  view() {
    const elapsedMs = Math.max(0, Math.floor(this.now() - this.#start));
    const leftMs = this.#limit === undefined ? undefined : Math.max(0, this.#limit - elapsedMs);
    return { mode: this.mode, elapsedMs, leftMs };
  }

  limits(base: BudgetLimits = {}): BudgetLimits {
    const { leftMs } = this.view();
    return leftMs === undefined
      ? base
      : {
          ...base,
          maxWallClockMs: Math.min(leftMs, base.maxWallClockMs ?? Infinity),
        };
  }

  brief(task: string): string {
    if (this.mode !== "sprint") return task;
    const seconds = Math.ceil((this.view().leftMs ?? 0) / 1000);
    return `${task}\n\n${sprint.trim().replace("{{seconds}}", String(seconds))}`;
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

  append(result: ToolResult): ToolResult {
    return { ...result, trailer: [result.trailer, this.stamp()].filter(Boolean).join("\n") };
  }

  stamp(): string {
    const { elapsedMs, leftMs } = this.view();
    const left = leftMs === undefined ? "unlimited" : duration(Math.ceil(leftMs / 1000));
    return `[time: elapsed=${duration(Math.floor(elapsedMs / 1000))}, left=${left}, mode=${this.mode}]`;
  }
}
