import type {
  TwinCandidate,
  TwinDecision,
  TwinDelegateInput,
  TwinSnapshot,
} from "../../shared/twin";
import type { TwinActivity } from "../../shared/twin-activity";
import type { AttachmentReference } from "../core/attachment-reference";
import type { RunBudget } from "../core/session/budget";
import type { Command, Event, ImagePart, RunResult, SessionEvent } from "../core/types";
import { TwinInferenceError } from "../twin/inference-error";
import { TwinRevisionLoopGuard } from "../twin/revision-loop";
import {
  dispatchTwinBargeIn,
  evidenceForFinalReview,
  finalSummaryText,
  isRepetitionError,
  PASSIVE_CHECKPOINT_TOOLS,
  TwinImageCollector,
  twinActivity,
  twinMessageText,
} from "./session-twin-media";
import { accountTwinUsage } from "./twin-accounting";

type TwinDelegatePhase = TwinDelegateInput["phase"];

export interface TwinRuntime {
  get(): Promise<TwinSnapshot>;
  delegate(input: TwinDelegateInput, signal: AbortSignal): Promise<TwinDecision>;
  observe?(
    input: {
      sessionId: string;
      text: string;
      precedingAssistant?: string | undefined;
      reference?: string | undefined;
    },
    signal?: AbortSignal,
  ): Promise<{ added: TwinCandidate[]; usage: TwinSnapshot["training"]["usage"] } | undefined>;
}

export interface SessionTwinDriverOptions {
  twin?: TwinRuntime;
  sessionId: () => string;
  ledger: RunBudget;
  emit: (event: Event) => void;
  sendToChat: (command: Command) => Promise<unknown>;
  sendToWorker?: (command: Command) => Promise<unknown>;
  isWorkerRunning?: () => boolean;
  onMainFinal?(result: RunResult, review: TwinFinalReviewOutcome): void;
  managedWorkerFinal?: boolean;
  loadMedia?: (sessionId: string, refs: readonly AttachmentReference[]) => Promise<ImagePart[]>;
}

export type TwinFinalReviewOutcome =
  | { outcome: "pass" | "skip" | "exhausted" | "error" | "cancelled" }
  | { outcome: "revise" | "ask_user"; text: string };

export const CHECKPOINT_STEP_INTERVAL = 6;

export class SessionTwinDriver {
  readonly #options: SessionTwinDriverOptions;
  readonly #userMessages: string[] = [];
  readonly #evidence: string[] = [];
  readonly #images = new TwinImageCollector();
  readonly #runAssistant: Record<"main" | "worker", string> = { main: "", worker: "" };
  readonly #revisionLoops = new TwinRevisionLoopGuard();
  #lastAssistant = "";
  #lastWorkerAssistant = "";
  #currentTask = "";
  #stepCount = 0;
  #correctionsInRun = 0;
  #reviewGeneration = 0;
  #workerActive = false;
  #mainInternal = false;
  #mainUsedWorker = false;
  #activeReview:
    | {
        controller: AbortController;
        sessionId: string;
        phase: TwinDelegatePhase;
        corrections: number;
      }
    | undefined;
  #disposed = false;

  constructor(options: SessionTwinDriverOptions, history: readonly Event[] = []) {
    this.#options = options;
    for (const event of history) this.#recordHistoryEvent(event);
  }

  note(event: Event): void {
    this.#recordHistoryEvent(event);
    if (this.#disposed || !this.#options.twin) return;

    if (
      event.type === "session.started" &&
      !event.internal &&
      !event.resumed &&
      !event.continuation &&
      event.role !== "worker" &&
      event.actor !== "twin"
    ) {
      this.#mainInternal = false;
      this.#mainUsedWorker = false;
      if (!this.#isWorkerActive()) {
        this.#abortReview();
        this.#stepCount = 0;
        this.#correctionsInRun = 0;
        this.#revisionLoops.reset();
        this.#evidence.length = 0;
        this.#images.clear();
        this.#runAssistant.main = "";
        this.#runAssistant.worker = "";
        this.#lastWorkerAssistant = "";
        this.#currentTask = event.prompt;
      }
      this.#images.record(event.sessionId, event.attachments);
      this.#observeUserMessage(event.prompt, this.#lastAssistant);
      return;
    }

    if (event.type === "steer.applied" && event.actor !== "twin") {
      this.#images.record(event.sessionId, event.attachments);
      if (!this.#isWorkerActive()) {
        this.#abortReview();
        this.#revisionLoops.reset();
      }
      this.#currentTask = event.text;
      this.#observeUserMessage(event.text, this.#lastAssistant);
      return;
    }

    if (event.type === "worker.event") {
      this.#noteInnerEvent(event.event, "worker");
      return;
    }

    this.#noteInnerEvent(event, "main");
  }

  async reviewWorkerFinal(result: RunResult): Promise<TwinFinalReviewOutcome> {
    this.#abortReview();
    const summaryText = finalSummaryText(result.summary, this.#lastWorkerAssistant);
    this.#lastWorkerAssistant = "";
    const evidence = evidenceForFinalReview(this.#evidence, summaryText);
    return this.#runDelegation(
      "final",
      "worker",
      "Inspect the agents' final output against my request and taste.",
      summaryText,
      evidence,
      false,
    );
  }

  isBusy(): boolean {
    return this.#activeReview !== undefined;
  }

  stop(): void {
    this.#abortReview(true);
  }

  dispose(): void {
    this.#disposed = true;
    this.#abortReview(false);
  }

  #isWorkerActive(): boolean {
    return this.#workerActive || Boolean(this.#options.isWorkerRunning?.());
  }

  #abortReview(emitCancelled = true): void {
    this.#reviewGeneration += 1;
    const active = this.#activeReview;
    if (!active) return;
    this.#activeReview = undefined;
    active.controller.abort();
    if (emitCancelled && !this.#disposed) {
      this.#emitActivity(
        active.sessionId,
        twinActivity(active.phase, "cancelled", active.corrections),
      );
    }
  }

  #recordHistoryEvent(event: Event): void {
    if (
      event.type === "session.started" &&
      !event.internal &&
      !event.resumed &&
      !event.continuation &&
      event.role !== "worker" &&
      event.actor !== "twin"
    ) {
      this.#userMessages.push(event.prompt);
      if (this.#userMessages.length > 16) this.#userMessages.shift();
      this.#currentTask = event.prompt;
    } else if (event.type === "steer.applied" && event.actor !== "twin") {
      this.#userMessages.push(event.text);
      if (this.#userMessages.length > 16) this.#userMessages.shift();
      this.#currentTask = event.text;
    } else if (event.type === "message.finished" && event.text.trim()) {
      this.#lastAssistant = event.text;
    } else if (
      event.type === "worker.event" &&
      event.event.type === "message.finished" &&
      event.event.text.trim()
    ) {
      this.#lastAssistant = event.event.text;
    }
  }

  #observeUserMessage(text: string, precedingAssistant: string): void {
    const twin = this.#options.twin;
    if (!twin?.observe) return;
    const sessionId = this.#options.sessionId();
    void twin
      .observe({
        sessionId,
        text,
        ...(precedingAssistant ? { precedingAssistant } : {}),
        reference: `session:${sessionId}`,
      })
      .then((result) => {
        if (!result || this.#disposed) return;
        accountTwinUsage(this.#options.ledger, result.usage);
      })
      .catch(() => undefined);
  }

  #noteInnerEvent(event: SessionEvent, target: "main" | "worker"): void {
    if (event.type === "session.started") {
      this.#runAssistant[target] = "";
      if (target === "worker") {
        this.#workerActive = true;
        this.#images.record(event.sessionId, event.attachments);
      } else {
        this.#mainInternal = Boolean(event.internal);
        this.#mainUsedWorker = false;
      }
      return;
    }

    if (event.type === "steer.applied" || event.type === "notice.applied") {
      this.#images.record(event.sessionId, event.attachments);
      return;
    }

    if (event.type === "tool.started") {
      if (target === "main" && event.call.name === "worker") this.#mainUsedWorker = true;
      return;
    }

    if (event.type === "tool.finished") {
      if (target === "main" && event.call.name === "worker") {
        this.#mainUsedWorker = true;
        return;
      }
      if (
        event.call.name === "worker" ||
        event.call.name === "done" ||
        event.call.name === "criterion" ||
        event.call.name === "ask_talker"
      )
        return;
      this.#images.record(event.sessionId, event.result.attachments);
      const summary = `${event.call.name}(${JSON.stringify(event.call.args).slice(0, 240)}): ${(event.result.ok ? event.result.output : (event.result.error ?? "failed")).slice(0, 600)}`;
      this.#evidence.push(summary);
      if (this.#evidence.length > 16) this.#evidence.shift();
      if (!PASSIVE_CHECKPOINT_TOOLS.has(event.call.name)) {
        this.#stepCount += 1;
        if (this.#stepCount % CHECKPOINT_STEP_INTERVAL === 0 && !this.#activeReview) {
          void this.#runDelegation("checkpoint", target, "Mid-work execution checkpoint.");
        }
      }
      return;
    }

    if (event.type === "message.finished" && event.text.trim()) {
      this.#runAssistant[target] = event.text;
      const entry = `assistant: ${event.text.slice(0, 800)}`;
      if (this.#evidence.at(-1) !== entry) {
        this.#evidence.push(entry);
        if (this.#evidence.length > 16) this.#evidence.shift();
      }
      return;
    }

    if (event.type === "run.interrupted") {
      if (target === "worker") this.#workerActive = false;
      this.#stepCount = 0;
      this.#abortReview(true);
      return;
    }

    if (event.type === "session.finished") {
      this.#stepCount = 0;
      const runAssistant = this.#runAssistant[target];
      this.#runAssistant[target] = "";
      if (target === "worker") {
        this.#workerActive = false;
        this.#lastWorkerAssistant = runAssistant;
      }
      if (
        event.result.stopReason === "stopped" ||
        event.result.stopReason === "error" ||
        event.result.stopReason === "budget"
      ) {
        this.#abortReview(true);
        return;
      }
      if (target === "worker" && this.#options.managedWorkerFinal) return;
      if (
        target === "main" &&
        (this.#isWorkerActive() || this.#mainUsedWorker || this.#mainInternal)
      )
        return;
      if (event.result.stopReason === "done" || event.result.stopReason === "end") {
        void this.#runFinalReview(event.result, target, runAssistant);
      }
    }
  }

  async #enabledSnapshot(): Promise<TwinSnapshot | undefined> {
    const twin = this.#options.twin;
    if (!twin) return undefined;
    try {
      const snapshot = await twin.get();
      if (!snapshot.enabled) return undefined;
      return snapshot;
    } catch {
      return undefined;
    }
  }

  async #runDelegation(
    phase: TwinDelegatePhase,
    target: "main" | "worker",
    directive: string,
    resultText?: string,
    evidenceOverride?: readonly string[],
    autoBargeIn = true,
  ): Promise<TwinFinalReviewOutcome> {
    const twin = this.#options.twin;
    if (!twin || this.#disposed || this.#activeReview) return { outcome: "skip" };
    if (this.#options.ledger.stopReason()) return { outcome: "skip" };
    const generation = this.#reviewGeneration;
    const snapshot = await this.#enabledSnapshot();
    if (!snapshot || this.#disposed || this.#activeReview || generation !== this.#reviewGeneration)
      return { outcome: "skip" };

    const sessionId = this.#options.sessionId();
    const controller = new AbortController();
    const corrections = this.#correctionsInRun;
    const active = { controller, sessionId, phase, corrections };
    this.#activeReview = active;
    this.#emitActivity(
      sessionId,
      twinActivity(phase, "running", corrections, {
        voice:
          phase === "final"
            ? "Checking the agents' summary against your standards..."
            : "Watching the agents' work in progress...",
      }),
    );

    try {
      const evidence = [...(evidenceOverride ?? this.#evidence)];
      const images = await this.#images.load(this.#options.loadMedia);
      const decision = await twin.delegate(
        {
          phase,
          userMessages: [...this.#userMessages],
          task: this.#currentTask || (this.#userMessages.at(-1) ?? "Current task"),
          directive,
          evidence,
          ...(resultText === undefined ? {} : { result: resultText }),
          ...(images.length ? { images } : {}),
        },
        controller.signal,
      );
      accountTwinUsage(this.#options.ledger, decision.usage);
      if (this.#disposed || controller.signal.aborted || generation !== this.#reviewGeneration)
        return { outcome: "cancelled" };

      if (decision.verdict === "revise") {
        const loopHit = this.#revisionLoops.observe({
          phase,
          voice: decision.voice,
          instructions: decision.instructions,
          resultText,
          lastEvidence: evidence.at(-1),
        });
        if (loopHit) {
          this.#emitActivity(
            sessionId,
            twinActivity(phase, "exhausted", corrections, {
              voice: loopHit.reason,
              entryIds: decision.entryIds,
              provider: decision.provider,
              model: decision.model,
              usage: decision.usage,
            }),
          );
          return { outcome: "exhausted" };
        }
      }

      const nextCorrections = decision.verdict === "revise" ? corrections + 1 : corrections;
      if (decision.verdict === "revise") this.#correctionsInRun = nextCorrections;
      this.#emitActivity(
        sessionId,
        twinActivity(phase, decision.verdict, nextCorrections, {
          emotion: decision.emotion,
          voice: decision.voice,
          instructions: decision.instructions,
          entryIds: decision.entryIds,
          provider: decision.provider,
          model: decision.model,
          usage: decision.usage,
        }),
      );

      if (decision.verdict === "revise") {
        if (autoBargeIn) await dispatchTwinBargeIn(decision, phase, target, this.#options);
        return { outcome: "revise", text: twinMessageText(decision) };
      }
      if (decision.verdict === "ask_user") {
        return { outcome: "ask_user", text: twinMessageText(decision) };
      }
      return { outcome: "pass" };
    } catch (error) {
      if (this.#disposed || controller.signal.aborted) return { outcome: "cancelled" };
      const exhausted = isRepetitionError(error);
      this.#emitActivity(
        sessionId,
        twinActivity(phase, exhausted ? "exhausted" : "error", corrections, {
          voice: error instanceof Error ? error.message : String(error),
          provider: error instanceof TwinInferenceError ? error.provider : "",
          model: error instanceof TwinInferenceError ? error.model : "",
          ...(error instanceof TwinInferenceError ? { usage: error.usage } : {}),
        }),
      );
      return { outcome: exhausted ? "exhausted" : "error" };
    } finally {
      if (this.#activeReview === active) {
        this.#activeReview = undefined;
      }
    }
  }

  async #runFinalReview(
    result: RunResult,
    target: "main" | "worker",
    runAssistant: string,
  ): Promise<void> {
    this.#abortReview();
    const summaryText = finalSummaryText(result.summary, runAssistant);
    const evidence = evidenceForFinalReview(this.#evidence, summaryText);
    const review = await this.#runDelegation(
      "final",
      target,
      "Inspect the agents' final output against my request and taste.",
      summaryText,
      evidence,
    );
    if (target === "main") this.#options.onMainFinal?.(result, review);
  }

  #emitActivity(sessionId: string, activity: TwinActivity): void {
    this.#options.emit({
      type: "twin.activity",
      sessionId,
      activity,
    });
  }
}
