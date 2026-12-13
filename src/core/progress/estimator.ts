import {
  isTaskProgressSettled,
  projectTaskProgress,
  TASK_PROGRESS_CAP,
  type TaskAttentionKind,
  type TaskPhase,
  type TaskProgress,
} from "../../../shared/task-progress";
import { StepPace } from "./pace";
import { ProofLedger, type TaskGate } from "./proof";
import {
  credit,
  expectedRemaining,
  expectedUnits,
  layPhases,
  PHASES,
  type PhaseCeilings,
  unitShare,
} from "./track";

export type TaskOutcome = "approved" | "unconfirmed" | "stopped" | "failed";

/** What the harness saw happen. The estimator reads no model prose and asks the model nothing. */
export type ProgressObservation =
  | { type: "explored" }
  | { type: "edited"; paths: readonly string[] }
  | { type: "checked"; passed: boolean }
  | { type: "milestone" }
  | { type: "tool_failed" }
  | { type: "planned"; completed: number; remaining: number; step?: string }
  | { type: "claimed" }
  | { type: "gate"; gate: TaskGate; passed: boolean }
  | { type: "reopened"; reason: "repairing" | "revising" }
  | { type: "attention"; kind: TaskAttentionKind; until?: number }
  | { type: "recovered"; kind: TaskAttentionKind }
  | { type: "waiting"; kind: "approval" | "question" }
  | { type: "resumed" }
  | { type: "settled"; outcome: TaskOutcome };

/** Share of the next unit that time alone may claim; the rest waits for the unit to finish. */
const DRIFT_REACH = 0.8;
const DRIFT_MIN = 0.002;
/** Smallest move of the confirmed value or the drift ceiling worth a new snapshot. */
const PUBLISH_STEP = 0.004;
const FAILURE_STREAK = 3;
// ponytail: evidence weights without a plan are judgment; track.ts names the calibration path.
const LIGHT_UNIT = 0.1;
const REVISIT_UNIT = 0.25;
const STICKY: readonly TaskAttentionKind[] = ["looping", "repairing", "revising"];

function differs(previous: TaskProgress, next: TaskProgress): boolean {
  return (
    previous.status !== next.status ||
    previous.phase !== next.phase ||
    previous.step !== next.step ||
    previous.attention?.kind !== next.attention?.kind ||
    previous.attention?.until !== next.attention?.until ||
    previous.detail?.unit !== next.detail?.unit ||
    previous.detail?.done !== next.detail?.done ||
    previous.detail?.total !== next.detail?.total ||
    (previous.eta === undefined) !== (next.eta === undefined) ||
    (previous.drift === undefined) !== (next.drift === undefined) ||
    Math.abs(next.confirmed - previous.confirmed) >= PUBLISH_STEP ||
    Math.abs((next.drift?.ceiling ?? 0) - (previous.drift?.ceiling ?? 0)) >= PUBLISH_STEP
  );
}

/**
 * Turns observations of one task into progress snapshots. Three rules hold throughout: the value
 * never decreases, time alone never carries it past the unit in progress, and it stays under the
 * cap until the harness settles the task with proof.
 */
export class TaskProgressEstimator {
  readonly #taskId: string;
  readonly #startedAt: number;
  readonly #pace = new StepPace();
  readonly #proof = new ProofLedger();
  #status: TaskProgress["status"] = "running";
  #phase: TaskPhase;
  #ceilings: PhaseCeilings;
  #confirmed: number;
  /** Weight of the units credited in the current phase while no plan counted them. */
  #units = 0;
  #plan: { completed: number; remaining: number; step?: string } | undefined;
  #failures = 0;
  #attention: TaskProgress["attention"];
  #clockAt: number;
  #activeMs: number;
  /** Working time since the last whole unit finished. */
  #unitMs = 0;
  #emitted: TaskProgress;

  /** `continued` is the last snapshot of the same task when a later run picks it up again. */
  constructor(taskId: string, at: number, continued?: TaskProgress) {
    const value = Math.min(TASK_PROGRESS_CAP, continued?.value ?? 0);
    this.#taskId = taskId;
    this.#startedAt = continued?.startedAt ?? at;
    this.#phase = continued && continued.phase !== "explore" ? "work" : "explore";
    this.#confirmed = value;
    this.#ceilings = layPhases(value, this.#phase);
    this.#activeMs = continued?.activeMs ?? 0;
    this.#clockAt = at;
    this.#emitted = this.#snapshot(value, at, continued ? continued.revision + 1 : 0);
  }

  /** The latest published snapshot. */
  get progress(): TaskProgress {
    return this.#emitted;
  }

  /** Applies one observation; returns a snapshot only when the picture changed enough to send. */
  observe(observation: ProgressObservation, at: number): TaskProgress | undefined {
    if (isTaskProgressSettled(this.#emitted)) return undefined;
    // What every client shows right now: the floor the next snapshot may not go under.
    const shown = projectTaskProgress(this.#emitted, at).value;
    const elapsed = Math.max(0, at - this.#clockAt);
    this.#clockAt += elapsed;
    if (this.#status === "running") {
      this.#activeMs += elapsed;
      this.#unitMs += elapsed;
    }
    this.#apply(observation, at, shown);
    const next = this.#snapshot(shown, at, this.#emitted.revision + 1);
    if (!differs(this.#emitted, next)) return undefined;
    this.#emitted = next;
    return next;
  }

  #apply(observation: ProgressObservation, at: number, shown: number): void {
    switch (observation.type) {
      case "explored":
        this.#succeeded();
        this.#explored();
        return;
      case "edited":
        this.#succeeded();
        this.#edited(observation.paths);
        return;
      case "checked":
        this.#checked(observation.passed, at);
        return;
      case "milestone":
        this.#succeeded();
        if (this.#phase === "verify") return;
        this.#enter("work");
        if (!this.#planGoverns()) this.#unit(1);
        return;
      case "tool_failed":
        this.#failed(at);
        return;
      case "planned":
        this.#planned(observation);
        return;
      case "claimed":
        this.#claimed();
        return;
      case "gate":
        this.#gate(observation.gate, observation.passed);
        return;
      case "reopened":
        this.#reopen(observation.reason, at, shown);
        return;
      case "attention":
        this.#attend(observation.kind, at, observation.until);
        return;
      case "recovered":
        this.#calm(observation.kind);
        return;
      case "waiting":
        this.#status = "waiting";
        this.#attention = { kind: observation.kind, since: at };
        return;
      case "resumed":
        if (this.#status !== "waiting") return;
        this.#status = "running";
        this.#attention = undefined;
        return;
      case "settled":
        this.#settle(observation.outcome);
        return;
    }
  }

  #explored(): void {
    if (this.#phase === "explore") {
      this.#unit(1);
      // Reading past the expected amount is the work itself, as in a research task.
      if (this.#units >= expectedUnits("explore")) this.#enter("work");
    } else if (this.#phase === "work" && !this.#planGoverns()) {
      this.#unit(LIGHT_UNIT);
    }
  }

  #edited(paths: readonly string[]): void {
    const fresh = this.#proof.edit(paths);
    if (this.#phase === "verify") return;
    this.#enter("work");
    if (!this.#planGoverns()) this.#unit(fresh > 0 ? 1 : REVISIT_UNIT);
  }

  #checked(passed: boolean, at: number): void {
    const covers = this.#proof.check(passed);
    if (!passed) {
      this.#failed(at);
      if (this.#proof.edited) this.#attend("check_failed", at);
      return;
    }
    this.#succeeded();
    this.#calm("check_failed");
    if (this.#phase === "explore") this.#explored();
    else if (this.#phase === "verify") {
      if (this.#proof.editsChecked()) this.#gate("checks", true);
    } else if (!this.#planGoverns()) this.#unit(covers ? 1 : LIGHT_UNIT);
  }

  #planned(plan: Extract<ProgressObservation, { type: "planned" }>): void {
    const credited = this.#plan?.completed ?? 0;
    if (plan.completed + plan.remaining === 0) {
      // A cleared checklist: evidence counts again and the next plan starts from zero.
      this.#plan = undefined;
      return;
    }
    this.#plan = {
      completed: plan.completed,
      remaining: plan.remaining,
      ...(plan.step ? { step: plan.step.slice(0, 240) } : {}),
    };
    if (this.#phase === "verify") return;
    this.#enter("work");
    const finished = plan.completed - credited;
    if (finished <= 0) return;
    this.#confirmed = credit(this.#confirmed, this.#ceilings.work, finished, plan.remaining);
    this.#advanced(finished);
  }

  #claimed(): void {
    if (this.#phase === "verify") return;
    this.#enter("verify");
    if (this.#proof.edited) this.#proof.require("checks");
    if (this.#proof.editsChecked()) this.#proof.pass("checks");
    const { done, total } = this.#proof.gates;
    if (done === 0) return;
    this.#confirmed = credit(this.#confirmed, this.#ceilings.verify, done, total - done);
    this.#advanced(done);
  }

  #gate(gate: TaskGate, passed: boolean): void {
    if (!passed) {
      this.#proof.fail(gate);
      return;
    }
    if (!this.#proof.pass(gate) || this.#phase !== "verify") return;
    const { done, total } = this.#proof.gates;
    this.#confirmed = credit(this.#confirmed, this.#ceilings.verify, 1, total - done);
    this.#advanced(1);
  }

  #reopen(reason: "repairing" | "revising", at: number, shown: number): void {
    this.#attention = { kind: reason, since: at };
    this.#proof.reopen();
    this.#units = 0;
    this.#unitMs = 0;
    if (this.#phase !== "verify") return;
    // Work and verification share the headroom above what the bar already shows.
    this.#confirmed = Math.max(this.#confirmed, shown);
    this.#ceilings = layPhases(this.#confirmed, "work");
    this.#phase = "work";
  }

  #settle(outcome: TaskOutcome): void {
    this.#attention = undefined;
    if (outcome === "stopped" || outcome === "failed") {
      this.#status = outcome;
      return;
    }
    if (outcome === "unconfirmed") {
      this.#status = "unverified";
      return;
    }
    this.#enter("verify");
    const proven = this.#proof.proven();
    this.#status = proven ? "complete" : "unverified";
    this.#confirmed = proven ? 1 : TASK_PROGRESS_CAP;
  }

  /** Credits `weight` of a unit while no plan states how many remain. */
  #unit(weight: number): void {
    const remaining = expectedRemaining(this.#phase, this.#units);
    const ceiling = this.#ceilings[this.#phase];
    this.#confirmed = credit(this.#confirmed, ceiling, weight, remaining - weight);
    this.#units += weight;
    if (weight >= 1) this.#advanced(1);
  }

  /** Whole units finished: their duration feeds the pace, and the trouble before them is over. */
  #advanced(units: number): void {
    this.#pace.record(this.#phase, this.#unitMs, units);
    this.#unitMs = 0;
    if (this.#attention && STICKY.includes(this.#attention.kind)) this.#attention = undefined;
  }

  #enter(phase: TaskPhase): void {
    const target = PHASES.indexOf(phase);
    if (target <= PHASES.indexOf(this.#phase)) return;
    // Entering a phase closes the ones before it, so their whole share is earned.
    const closed = PHASES[target - 1];
    if (closed) this.#confirmed = Math.max(this.#confirmed, this.#ceilings[closed]);
    this.#phase = phase;
    this.#units = 0;
    this.#unitMs = 0;
  }

  #succeeded(): void {
    this.#failures = 0;
    this.#calm("failing");
    this.#calm("retrying");
  }

  #failed(at: number): void {
    this.#failures += 1;
    if (this.#failures >= FAILURE_STREAK && !this.#attention) this.#attend("failing", at);
  }

  #attend(kind: TaskAttentionKind, at: number, until?: number): void {
    // A wait for the user outranks any trouble reported while it lasts.
    if (this.#status === "waiting") return;
    const since = this.#attention?.kind === kind ? this.#attention.since : at;
    this.#attention = { kind, since, ...(until === undefined ? {} : { until }) };
  }

  #calm(kind: TaskAttentionKind): void {
    if (this.#attention?.kind === kind) this.#attention = undefined;
  }

  #planGoverns(): boolean {
    return this.#plan !== undefined && this.#plan.remaining > 0;
  }

  /** Units the current phase still needs, as far as anything states or suggests. */
  #openUnits(): number {
    if (this.#phase === "verify") {
      const { done, total } = this.#proof.gates;
      return Math.max(1, total - done);
    }
    if (this.#phase === "work" && this.#plan && this.#plan.remaining > 0) {
      return this.#plan.remaining;
    }
    return expectedRemaining(this.#phase, this.#units);
  }

  #drift(value: number): TaskProgress["drift"] {
    if (this.#status !== "running") return undefined;
    const ceiling = this.#ceilings[this.#phase];
    const share = unitShare(this.#confirmed, ceiling, this.#openUnits());
    const target = Math.min(ceiling, this.#confirmed + DRIFT_REACH * share);
    if (target - value < DRIFT_MIN) return undefined;
    return { ceiling: target, tauMs: this.#pace.typical(this.#phase) };
  }

  #detail(): TaskProgress["detail"] {
    if (this.#phase === "verify") {
      const gates = this.#proof.gates;
      return gates.total > 0 ? { unit: "gates", ...gates } : undefined;
    }
    if (this.#plan) {
      const total = this.#plan.completed + this.#plan.remaining;
      return { unit: "steps", done: this.#plan.completed, total };
    }
    return this.#proof.files > 0 ? { unit: "files", done: this.#proof.files } : undefined;
  }

  /** By the fastest and the slowest of the recent plan steps; no plan, no estimate. */
  #eta(): TaskProgress["eta"] {
    if (this.#status !== "running" || this.#phase !== "work" || !this.#plan) return undefined;
    const spread = this.#pace.spread("work");
    if (!spread || this.#plan.remaining === 0) return undefined;
    const later = this.#plan.remaining - 1;
    const lowMs = later * spread.fastestMs + Math.max(0, spread.fastestMs - this.#unitMs);
    const highMs = later * spread.slowestMs + Math.max(0, spread.slowestMs - this.#unitMs);
    return highMs > 0 ? { lowMs: Math.round(lowMs), highMs: Math.round(highMs) } : undefined;
  }

  #snapshot(shown: number, at: number, revision: number): TaskProgress {
    const limit = this.#status === "complete" ? 1 : TASK_PROGRESS_CAP;
    const value = Math.min(limit, Math.max(shown, this.#confirmed));
    const drift = this.#drift(value);
    const detail = this.#detail();
    const eta = this.#eta();
    const step = this.#phase === "work" ? this.#plan?.step : undefined;
    return {
      taskId: this.#taskId,
      revision,
      status: this.#status,
      phase: this.#phase,
      value,
      confirmed: Math.min(value, this.#confirmed),
      at,
      startedAt: this.#startedAt,
      activeMs: Math.round(this.#activeMs),
      ...(drift ? { drift } : {}),
      ...(detail ? { detail } : {}),
      ...(step ? { step } : {}),
      ...(this.#attention ? { attention: this.#attention } : {}),
      ...(eta ? { eta } : {}),
    };
  }
}
