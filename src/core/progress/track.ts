import { TASK_PROGRESS_CAP, type TaskPhase } from "../../../shared/task-progress";

export const PHASES: readonly TaskPhase[] = ["explore", "work", "verify"];

// ponytail: shares and unit counts are judgment priors, not measurements. Calibrate them from
// recorded runs once telemetry carries per-phase durations and unit counts.
const PHASE_WEIGHT: Record<TaskPhase, number> = { explore: 0.15, work: 0.6, verify: 0.2 };
const EXPECTED_UNITS: Record<TaskPhase, number> = { explore: 6, work: 4, verify: 2 };
const MIN_REMAINING: Record<TaskPhase, number> = { explore: 2, work: 2, verify: 1 };

export type PhaseCeilings = Record<TaskPhase, number>;

/**
 * Phases own shares of the headroom that is left, never fixed positions on the bar. Laying them
 * again above the current value is how reopened work gets room without the bar going back.
 */
export function layPhases(value: number, from: TaskPhase): PhaseCeilings {
  const open = PHASES.slice(PHASES.indexOf(from));
  const total = open.reduce((sum, phase) => sum + PHASE_WEIGHT[phase], 0);
  const headroom = Math.max(0, TASK_PROGRESS_CAP - value);
  const ceilings: PhaseCeilings = { explore: value, work: value, verify: value };
  let used = 0;
  for (const phase of open) {
    used += PHASE_WEIGHT[phase];
    ceilings[phase] = value + (headroom * used) / total;
  }
  ceilings.verify = Math.max(value, TASK_PROGRESS_CAP);
  return ceilings;
}

/** Units a phase usually takes when no plan says how many there are. */
export function expectedUnits(phase: TaskPhase): number {
  return EXPECTED_UNITS[phase];
}

/** Units still expected after `done` of them, never fewer than the phase minimum. */
export function expectedRemaining(phase: TaskPhase, done: number): number {
  return Math.max(MIN_REMAINING[phase], EXPECTED_UNITS[phase] - done);
}

/**
 * Value after `done` of the `done + remaining` open units finish. Open units own equal shares of
 * the headroom below `ceiling`, so added units shrink future steps and never take back a past one.
 */
export function credit(value: number, ceiling: number, done: number, remaining: number): number {
  if (done <= 0 || ceiling <= value) return value;
  const left = Math.max(0, remaining);
  return ceiling - ((ceiling - value) * left) / (left + done);
}

/** Share of the headroom the next whole unit owns. */
export function unitShare(value: number, ceiling: number, remaining: number): number {
  return remaining > 0 ? Math.max(0, ceiling - value) / remaining : 0;
}
