import {
  isTaskProgressSettled,
  type TaskProgress,
  TaskProgressSchema,
} from "../../shared/task-progress";
import type { TwinActivity } from "../../shared/twin-activity";
import type { WorkerAcceptance } from "../../shared/worker-assignment";
import {
  type ProgressObservation,
  type TaskOutcome,
  TaskProgressEstimator,
} from "../core/progress/estimator";
import { sessionEvidence } from "../core/progress/evidence";
import { type ProbeInput, ProgressProbe } from "../core/progress/probe";
import { ActivityHistory } from "../core/progress/track";
import type { Event, RunResult, SessionEvent } from "../core/types";
import type { TwinFinalReviewOutcome } from "./session-twin";

type Snapshot = Extract<Event, { type: "task.progress" }>;

function latest(events: readonly Event[]): Snapshot | undefined {
  const event = events.findLast((item) => item.type === "task.progress");
  if (event?.type !== "task.progress") return undefined;
  const parsed = TaskProgressSchema.safeParse(event.progress);
  return parsed.success ? { ...event, progress: parsed.data } : undefined;
}

/** Never count time while the process was down, even if it died waiting for final review. */
export function interruptedProgress(events: readonly Event[]): Snapshot | undefined {
  const event = latest(events);
  if (!event || isTaskProgressSettled(event.progress)) return undefined;
  const { drift, attention, eta, ...progress } = event.progress;
  return {
    ...event,
    progress: { ...progress, revision: progress.revision + 1, status: "stopped" },
  };
}

/** One estimator per assignment. A Worker may span many Talker wakes and several review rounds. */
export class TaskProgressTracker {
  readonly #history = new ActivityHistory();
  #probe = new ProgressProbe();
  readonly probe = (input: ProbeInput): void => {
    const task = this.#task;
    if (!task) return;
    const rounds = task.progress.rounds;
    this.#probe.sample(input, task.progress, (answer) => {
      if (this.#task === task && task.progress.rounds <= rounds + 1)
        this.#observe({ type: "estimate", percent: answer.percent, confidence: answer.confidence });
    });
  };
  #last: Snapshot | undefined;
  #task: TaskProgressEstimator | undefined;
  #sessionId = "";
  #revision = 0;
  /** Twin is at its last look; an accepted Worker result waits here for its verdict. */
  #looking = false;
  #accepted: TaskOutcome | undefined;
  #singleRun = false;
  #pending: RunResult | undefined;
  readonly #waits = new Map<string, "approval" | "question">();
  readonly #shell = new Set<string>();

  constructor(
    private readonly mode: "single" | "worker",
    events: readonly Event[],
    private readonly publish: (event: Snapshot) => void,
  ) {
    for (const item of events) {
      if (item.type !== "task.progress" || item.progress?.status !== "complete") continue;
      const parsed = TaskProgressSchema.safeParse(item.progress);
      if (parsed.success) this.#history.record(parsed.data);
    }
    this.#last = latest(events);
  }

  note(event: Event): void {
    if (this.mode === "worker") {
      if (event.type === "worker.acceptance") this.#acceptance(event.sessionId, event.acceptance);
      else if (event.type === "worker.event") this.#work(event.event);
      else if (event.type === "twin.activity" && event.activity.phase === "final")
        this.#twinFinal(event.activity.state);
      return;
    }
    if (event.type === "worker.event") return;
    if (event.type === "session.started") {
      this.#singleRun = !event.internal;
      if (event.actor === "twin" && this.#task) {
        this.#probe.note(event);
        this.#pending = undefined;
        this.#observe({ type: "reopened", reason: "revising" });
        return;
      }
      if (this.#task) this.#finish("stopped");
      if (!this.#singleRun) return;
      const prior = this.#last;
      if (
        (event.resumed || event.continuation) &&
        prior?.sessionId === event.sessionId &&
        prior.progress.status !== "complete"
      )
        this.#start(event.sessionId, prior.progress.taskId, prior.progress);
      else this.#start(event.sessionId, crypto.randomUUID());
      return;
    }
    if (!this.#singleRun) return;
    if (event.type === "session.finished") {
      this.#singleRun = false;
      if (!this.#task) return;
      const result = event.result;
      if (result.stopReason === "stopped") this.#finish("stopped");
      else if (result.stopReason !== "done" && result.stopReason !== "end") this.#finish("failed");
      else {
        this.#pending = result;
        this.#observe({ type: "claimed" });
      }
      return;
    }
    this.#work(event);
  }

  /** A late async review must never approve a newer run, even in the same chat. */
  reviewed(result: RunResult, review: TwinFinalReviewOutcome): void {
    if (this.#pending !== result) return;
    if (review.outcome === "revise" && review.text) return;
    if (review.outcome === "pass") this.#observe({ type: "gate", gate: "review", passed: true });
    this.#finish(
      review.outcome === "cancelled" ? "stopped" : result.pass ? "approved" : "unconfirmed",
    );
  }

  /** The Worker's result stands without Twin, but only its verdict closes the last gate. */
  #twinFinal(state: TwinActivity["state"]): void {
    if (state === "running") {
      this.#looking = true;
      return;
    }
    this.#looking = false;
    if (state === "pass") this.#observe({ type: "gate", gate: "review", passed: true });
    const outcome = this.#accepted;
    this.#accepted = undefined;
    if (outcome) this.#finish(state === "revise" ? "unconfirmed" : outcome);
  }

  stopReview(): void {
    if (this.#pending) this.#finish("stopped");
  }

  #acceptance(sessionId: string, state: WorkerAcceptance): void {
    const { phase, revision, taskId } = state;
    if (phase === "running") {
      if (this.#task?.progress.taskId !== taskId) {
        if (this.#task) this.#finish("stopped");
        const previous = this.#last?.progress;
        const continued = previous?.taskId === taskId ? previous : undefined;
        if (continued?.status === "complete") return;
        this.#start(sessionId, taskId, continued);
      } else if (revision > this.#revision) {
        this.#shell.clear();
        this.#observe({ type: "reopened", reason: "revising" });
      }
      this.#revision = revision;
    }
    if (taskId !== this.#task?.progress.taskId || revision !== this.#revision) return;
    if (phase === "running" && !state.legacy && state.criteria.length > 1) {
      const completed = state.criteria.filter((item) => item.status === "met").length;
      this.#observe({
        type: "planned",
        unit: "criteria",
        completed,
        remaining: state.criteria.length - completed,
      });
    }
    const passed = state.criteria.every((item) => item.status === "met");
    this.#observe({ type: "gate", gate: "criteria", passed });
    if (phase === "reviewing") this.#observe({ type: "claimed" });
    else if (phase === "accepted") {
      const outcome = passed ? "approved" : "unconfirmed";
      if (this.#looking) this.#accepted = outcome;
      else this.#finish(outcome);
    } else if (phase === "unconfirmed") this.#finish("unconfirmed");
    else if (phase === "stopped" || phase === "error")
      this.#finish(phase === "error" ? "failed" : "stopped");
  }

  #work(event: SessionEvent): void {
    if (!this.#task) return;
    if (event.type === "session.finished") this.#probe.cancel();
    this.#probe.note(event);
    const leaf = event.type === "subagent.event" ? event.event : event;
    switch (leaf.type) {
      case "approval.requested":
        this.#waits.set(leaf.approval.id, "approval");
        this.#waiting();
        return;
      case "question.requested":
        if (leaf.question.background) return;
        this.#waits.set(leaf.question.id, "question");
        this.#waiting();
        return;
      case "approval.resolved":
        if (this.#waits.delete(leaf.id)) this.#waiting();
        return;
      case "question.resolved":
        if (this.#waits.delete(leaf.resolution.id)) this.#waiting();
        return;
    }
    if (event.type === "steer.applied" && this.mode === "single") {
      this.#shell.clear();
      this.#observe({ type: "reopened", reason: "revising" });
    }
    if (
      event.type === "tool.started" &&
      (event.call.name === "bash" || event.call.name === "terminal")
    )
      this.#shell.add(event.call.id);
    const observation = sessionEvidence(event);
    // A command already running when another tool edited a file cannot certify that edit.
    if (
      event.type === "tool.finished" &&
      !this.#shell.delete(event.call.id) &&
      observation?.type === "checked" &&
      observation.passed
    )
      return;
    if (observation?.type === "edited" || observation?.type === "reopened") this.#shell.clear();
    if (observation) this.#observe(observation);
  }

  #waiting(): void {
    const kind = this.#waits.values().next().value;
    this.#observe(kind ? { type: "waiting", kind } : { type: "resumed" });
  }

  #start(sessionId: string, id: string, continued?: TaskProgress): void {
    this.#sessionId = sessionId;
    this.#probe = new ProgressProbe();
    this.#task = new TaskProgressEstimator(id, Date.now(), continued, this.#history.scale());
    this.#send(this.#task.progress);
  }

  #finish(outcome: TaskOutcome): void {
    this.#observe({ type: "settled", outcome });
    this.#task = undefined;
    this.#pending = undefined;
    this.#accepted = undefined;
    this.#waits.clear();
    this.#shell.clear();
  }

  #observe(observation: ProgressObservation): void {
    if (
      observation.type === "settled" ||
      observation.type === "reopened" ||
      observation.type === "claimed" ||
      observation.type === "waiting" ||
      observation.type === "attention"
    )
      this.#probe.cancel();
    const progress = this.#task?.observe(observation, Date.now());
    if (progress) this.#send(progress);
  }

  #send(progress: TaskProgress): void {
    this.#last = { type: "task.progress", sessionId: this.#sessionId, progress };
    this.#history.record(progress);
    this.publish(this.#last);
  }
}
