import { z } from "zod";

/** Progress holds here until the harness has proof; only a verified finish reaches 1. */
export const TASK_PROGRESS_CAP = 0.95;

export const TaskPhaseSchema = z.enum(["explore", "work", "verify"]);
export type TaskPhase = z.infer<typeof TaskPhaseSchema>;

export const TaskProgressStatusSchema = z.enum([
  "running",
  "waiting",
  "complete",
  "unverified",
  "stopped",
  "failed",
]);
export type TaskProgressStatus = z.infer<typeof TaskProgressStatusSchema>;

export const TaskAttentionKindSchema = z.enum([
  "approval",
  "question",
  "retrying",
  "check_failed",
  "failing",
  "looping",
  "repairing",
  "revising",
]);
export type TaskAttentionKind = z.infer<typeof TaskAttentionKindSchema>;

const fraction = z.number().min(0).max(1);
const duration = z.number().nonnegative();

/** One authoritative snapshot of how far the current task is, ordered by `revision` within a task. */
export const TaskProgressSchema = z.object({
  taskId: z.string().min(1).max(200),
  revision: z.number().int().nonnegative(),
  status: TaskProgressStatusSchema,
  phase: TaskPhaseSchema,
  /** What the bar shows at `at`. It never decreases within a task. */
  value: fraction,
  /** The part of `value` that finished steps, checks and gates account for. */
  confirmed: fraction,
  at: z.number(),
  startedAt: z.number(),
  /** Working time up to `at`; waits for the user are left out. */
  activeMs: duration,
  /** While running, the bar may approach `ceiling` with time constant `tauMs` and never pass it. */
  drift: z.object({ ceiling: fraction, tauMs: z.number().positive() }).optional(),
  detail: z
    .object({
      unit: z.enum(["steps", "files", "gates"]),
      done: z.number().int().nonnegative(),
      total: z.number().int().positive().optional(),
    })
    .optional(),
  /** The plan item in progress, in the model's words. */
  step: z.string().max(240).optional(),
  /** Why the task is not advancing normally; absent when it is. */
  attention: z
    .object({ kind: TaskAttentionKindSchema, since: z.number(), until: z.number().optional() })
    .optional(),
  /** Working time left at `at`, as a range. Absent when there is no basis for one. */
  eta: z.object({ lowMs: duration, highMs: duration }).optional(),
});
export type TaskProgress = z.infer<typeof TaskProgressSchema>;

export interface TaskProgressView {
  /** Position of the bar at `now`, from 0 to 1. */
  value: number;
  /** Whole percent already reached; 100 only for a complete task. */
  percent: number;
  elapsedMs: number;
  eta?: { lowMs: number; highMs: number };
}

const SETTLED: ReadonlySet<TaskProgressStatus> = new Set([
  "complete",
  "unverified",
  "stopped",
  "failed",
]);

/** A settled task takes no more evidence; a later run of the same task continues from its value. */
export function isTaskProgressSettled(progress: Pick<TaskProgress, "status">): boolean {
  return SETTLED.has(progress.status);
}

/**
 * The bar at `now`. Between snapshots a running task approaches its drift ceiling exponentially.
 * The approach is memoryless, so the core publishes on real events only, every client computes
 * the same position, and a snapshot taken mid-drift continues the same curve.
 */
export function projectTaskProgress(progress: TaskProgress, now: number): TaskProgressView {
  const running = progress.status === "running";
  const sinceMs = running ? Math.max(0, now - progress.at) : 0;
  const drift = running ? progress.drift : undefined;
  const value =
    drift && drift.ceiling > progress.value
      ? progress.value + (drift.ceiling - progress.value) * (1 - Math.exp(-sinceMs / drift.tauMs))
      : progress.value;
  const highMs = running && progress.eta ? progress.eta.highMs - sinceMs : 0;
  return {
    value,
    // The epsilon keeps 0.95 at 95: binary floats put 0.95 * 100 just under it.
    percent: Math.floor(value * 100 + 1e-6),
    elapsedMs: progress.activeMs + sinceMs,
    ...(progress.eta && highMs > 0
      ? { eta: { lowMs: Math.max(0, progress.eta.lowMs - sinceMs), highMs } }
      : {}),
  };
}
