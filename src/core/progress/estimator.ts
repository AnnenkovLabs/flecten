import {
  isTaskProgressSettled,
  projectTaskProgress,
  TASK_PROGRESS_CAP,
  type TaskAttentionKind,
  type TaskProgress,
} from "../../../shared/task-progress";
import { StepPace } from "./pace";
import { ProofLedger, type TaskGate } from "./proof";
import { WorkTrack } from "./track";

export type TaskOutcome = "approved" | "unconfirmed" | "stopped" | "failed";

export type ProgressObservation =
  | { type: "activity" | "round" | "tool_failed" | "claimed" | "resumed" }
  | { type: "edited"; paths: readonly string[] }
  | { type: "checked"; passed: boolean }
  | {
      type: "planned";
      completed: number;
      remaining: number;
      step?: string;
      unit?: "criteria" | "steps";
    }
  | { type: "estimate"; percent: number; confidence: "medium" | "high" }
  | { type: "gate"; gate: TaskGate; passed: boolean }
  | { type: "reopened"; reason: "repairing" | "revising" }
  | { type: "attention"; kind: TaskAttentionKind; until?: number }
  | { type: "recovered"; kind: TaskAttentionKind }
  | { type: "waiting"; kind: "approval" | "question" }
  | { type: "settled"; outcome: TaskOutcome };

/** Evidence and display position have separate floors. No clock or model can pass a gate. */
export class TaskProgressEstimator {
  readonly #track: WorkTrack;
  readonly #proof: ProofLedger;
  readonly #roundPace = new StepPace();
  #itemPace = new StepPace();
  #status: TaskProgress["status"] = "running";
  #reviewing = false;
  #productive = false;
  #failures = 0;
  #attention: TaskProgress["attention"];
  #wait: TaskProgress["attention"];
  #estimate: TaskProgress["estimate"];
  #clockAt: number;
  #activeMs: number;
  #itemMs = 0;
  #roundMs = 0;
  #emitted: TaskProgress;

  constructor(
    readonly taskId: string,
    at: number,
    prior?: TaskProgress,
    scale = 6,
  ) {
    this.#track = new WorkTrack(scale, prior);
    this.#proof = new ProofLedger(prior);
    this.#clockAt = at;
    this.#activeMs = prior?.activeMs ?? 0;
    this.#emitted = this.#snapshot(
      prior?.value ?? 0,
      prior?.startedAt ?? at,
      prior ? prior.revision + 1 : 0,
    );
  }

  get progress(): TaskProgress {
    return this.#emitted;
  }

  observe(observation: ProgressObservation, at: number): TaskProgress | undefined {
    const prev = this.#emitted;
    if (isTaskProgressSettled(prev)) return undefined;
    at = Math.max(at, this.#clockAt);
    const shown = projectTaskProgress(prev, at).value;
    const elapsed = at - this.#clockAt;
    this.#clockAt = at;
    if (this.#status === "running") {
      this.#activeMs += elapsed;
      this.#itemMs += elapsed;
      this.#roundMs += elapsed;
    }
    this.#apply(observation, shown);
    const next = this.#snapshot(shown, prev.startedAt, prev.revision + 1);
    if (
      prev.status === next.status &&
      prev.phase === next.phase &&
      prev.basis === next.basis &&
      prev.rounds === next.rounds &&
      prev.step === next.step &&
      prev.attention?.kind === next.attention?.kind &&
      prev.attention?.until === next.attention?.until &&
      prev.detail?.unit === next.detail?.unit &&
      prev.detail?.done === next.detail?.done &&
      prev.detail?.total === next.detail?.total &&
      prev.check === next.check &&
      prev.reviewed === next.reviewed &&
      prev.estimate === next.estimate &&
      next.confirmed === prev.confirmed &&
      next.value === shown
    )
      return undefined;
    this.#emitted = next;
    return next;
  }

  #apply(obs: ProgressObservation, shown: number): void {
    switch (obs.type) {
      case "edited":
        this.#proof.edit(obs.paths);
        this.#productive = true;
        return;
      case "activity":
        this.#productive = true;
        return;
      case "round":
        if (this.#productive && !this.#reviewing && this.#status === "running") {
          this.#failures = 0;
          if (this.#attention?.kind !== "check_failed") this.#attention = undefined;
          this.#track.round();
          this.#roundPace.record(this.#roundMs);
          this.#roundMs = 0;
        }
        this.#productive = false;
        return;
      case "estimate":
        if (this.#reviewing || this.#status !== "running" || this.#attention) return;
        this.#estimate = { percent: obs.percent, confidence: obs.confidence, at: this.#clockAt };
        // A single optimistic answer cannot spend the rest of the display range.
        this.#track.position = Math.max(
          this.#track.position,
          Math.min(
            this.#track.scope ? this.#track.next : this.#track.limit,
            obs.percent / 100,
            shown + (obs.confidence === "high" ? 0.15 : 0.08),
          ),
        );
        return;
      case "tool_failed":
        if (++this.#failures >= 3 && !this.#attention) this.#attend("failing");
        return;
      case "planned": {
        const unit = obs.unit ?? "steps";
        if (this.#track.scope?.unit === "criteria" && unit === "steps") return;
        if (this.#track.scope?.unit !== unit) {
          this.#itemMs = 0;
          this.#itemPace = new StepPace();
        }
        const finished = this.#track.report(
          {
            unit,
            done: obs.completed,
            total: obs.completed + obs.remaining,
            ...(obs.step ? { step: obs.step.slice(0, 240) } : {}),
          },
          shown,
        );
        if (finished) {
          this.#itemPace.record(this.#itemMs, finished);
          this.#itemMs = 0;
          this.#productive = true;
        }
        return;
      }
      case "checked":
        this.#proof.check = obs.passed ? "passed" : "failed";
        if (!obs.passed) this.#attend("check_failed");
        else {
          this.#productive = true;
          if (this.#attention?.kind === "check_failed") this.#attention = undefined;
        }
        return;
      case "claimed":
        this.#reviewing = true;
        this.#attention = undefined;
        return;
      case "gate":
        if (obs.gate === "criteria") this.#proof.criteria = obs.passed;
        else this.#proof.reviewed = obs.passed;
        return;
      case "reopened":
        this.#reviewing = false;
        this.#productive = false;
        this.#proof.reopen();
        this.#track.reopen(shown);
        this.#itemPace = new StepPace();
        this.#roundMs = this.#itemMs = 0;
        this.#estimate = undefined;
        this.#attend(obs.reason);
        return;
      case "attention":
        if (obs.kind === "looping") this.#productive = false;
        this.#attend(obs.kind, obs.until);
        return;
      case "recovered":
        if (this.#attention?.kind === obs.kind) this.#attention = undefined;
        return;
      case "waiting":
        this.#status = "waiting";
        this.#wait = { kind: obs.kind, since: this.#clockAt };
        return;
      case "resumed":
        this.#status = "running";
        this.#wait = undefined;
        return;
      case "settled":
        this.#wait = undefined;
        this.#attention = undefined;
        if (obs.outcome === "stopped" || obs.outcome === "failed") this.#status = obs.outcome;
        else if (obs.outcome === "unconfirmed") this.#status = "unverified";
        else {
          this.#reviewing = true;
          const { done, total } = this.#proof.gates;
          this.#status = done === total ? "complete" : "unverified";
          this.#track.position = this.#status === "complete" ? 1 : TASK_PROGRESS_CAP;
        }
    }
  }

  #attend(kind: TaskAttentionKind, until?: number): void {
    const since = this.#attention?.kind === kind ? this.#attention.since : this.#clockAt;
    this.#attention = { kind, since, ...(until === undefined ? {} : { until }) };
  }

  #snapshot(shown: number, startedAt: number, revision: number): TaskProgress {
    const track = this.#track;
    const scope = track.scope;
    const review = this.#reviewing;
    const proof = this.#proof;
    const confirmed = this.#status === "complete" ? 1 : track.confirmed;
    const value = Math.max(shown, track.position, confirmed, review ? track.limit : 0);
    const attention = this.#wait ?? this.#attention;
    const moving = this.#status === "running" && !attention;
    const next = review ? TASK_PROGRESS_CAP : track.next;
    const ceiling = Math.min(TASK_PROGRESS_CAP, value + (next - value) * 0.8);
    const eta =
      moving && !review && scope
        ? this.#itemPace.eta(scope.total - scope.done, this.#itemMs)
        : undefined;
    const detail: TaskProgress["detail"] = review
      ? { unit: "gates", ...proof.gates }
      : scope
        ? { unit: scope.unit, done: scope.done, total: scope.total }
        : proof.files
          ? { unit: "files", done: proof.files }
          : { unit: "rounds", done: track.rounds };
    return {
      taskId: this.taskId,
      revision,
      status: this.#status,
      phase: review ? "reviewing" : "working",
      basis: review ? "review" : (scope?.unit ?? (this.#estimate ? "model" : "activity")),
      rounds: track.rounds,
      check: proof.check,
      reviewed: proof.reviewed,
      value,
      confirmed,
      at: this.#clockAt,
      startedAt,
      activeMs: this.#activeMs,
      detail,
      ...(this.#estimate ? { estimate: this.#estimate } : {}),
      ...(moving && ceiling > value
        ? {
            drift: {
              ceiling,
              tauMs: scope && !review ? this.#itemPace.typical() : this.#roundPace.typical(),
            },
          }
        : {}),
      ...(scope?.step && !review ? { step: scope.step } : {}),
      ...(attention ? { attention } : {}),
      ...(eta ? { eta } : {}),
    };
  }
}
