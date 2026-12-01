import type {
  TwinCandidate,
  TwinDecision,
  TwinDelegateInput,
  TwinSnapshot,
} from "../../shared/twin";
import type { TwinActivity } from "../../shared/twin-activity";
import { RepetitionLoopError } from "../core/loop/repetition";
import type { RunBudget } from "../core/session/budget";
import type { Command, Event, RunResult, SessionEvent } from "../core/types";
import { TwinInferenceError } from "../twin/inference-error";
import { TwinRevisionLoopGuard } from "../twin/revision-loop";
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
}

const CHECKPOINT_STEP_INTERVAL = 2;

function isRepetitionError(error: unknown): boolean {
  if (error instanceof RepetitionLoopError) return true;
  if (error instanceof TwinInferenceError && error.cause instanceof RepetitionLoopError) {
    return true;
  }
  return false;
}

function twinMessageText(decision: TwinDecision): string {
  const voice = decision.voice.trim();
  const instructions = decision.instructions.trim();
  if (!instructions || voice.includes(instructions)) return voice;
  return `${voice}\n\n${instructions}`;
}

function finalSummaryText(summary: string, lastAssistant: string): string {
  const primary = summary.trim();
  const fallback = lastAssistant.trim();
  if (!primary) return fallback;
  if (!fallback || primary === fallback || primary.includes(fallback)) return primary;
  if (fallback.includes(primary)) return fallback;
  return `${primary}\n\n${fallback}`;
}

function evidenceForFinalReview(evidence: readonly string[], summaryText: string): string[] {
  const trimmed = summaryText.trim();
  if (!trimmed || evidence.length === 0) return [...evidence];
  const last = evidence.at(-1);
  if (last?.startsWith("assistant: ")) {
    const snippet = last.slice("assistant: ".length).trim();
    if (snippet && (trimmed === snippet || trimmed.includes(snippet))) {
      return evidence.slice(0, -1);
    }
  }
  return [...evidence];
}

export class SessionTwinDriver {
  readonly #options: SessionTwinDriverOptions;
  readonly #userMessages: string[] = [];
  readonly #evidence: string[] = [];
  readonly #runAssistant: Record<"main" | "worker", string> = { main: "", worker: "" };
  readonly #revisionLoops = new TwinRevisionLoopGuard();
  #lastAssistant = "";
  #currentTask = "";
  #stepCount = 0;
  #correctionsInRun = 0;
  #reviewGeneration = 0;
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
      this.#abortReview();
      this.#stepCount = 0;
      this.#correctionsInRun = 0;
      this.#revisionLoops.reset();
      this.#evidence.length = 0;
      this.#runAssistant.main = "";
      this.#runAssistant.worker = "";
      this.#currentTask = event.prompt;
      this.#observeUserMessage(event.prompt, this.#lastAssistant);
      return;
    }

    if (event.type === "steer.applied" && event.actor !== "twin") {
      this.#abortReview();
      this.#revisionLoops.reset();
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

  #abortReview(emitCancelled = true): void {
    this.#reviewGeneration += 1;
    const active = this.#activeReview;
    if (!active) return;
    this.#activeReview = undefined;
    active.controller.abort();
    if (emitCancelled && !this.#disposed) {
      this.#emitActivity(active.sessionId, {
        phase: active.phase,
        state: "cancelled",
        emotion: "calm",
        voice: "",
        instructions: "",
        entryIds: [],
        corrections: active.corrections,
        provider: "",
        model: "",
      });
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
      return;
    }

    if (event.type === "tool.finished") {
      if (
        event.call.name === "worker" ||
        event.call.name === "done" ||
        event.call.name === "criterion" ||
        event.call.name === "ask_talker"
      )
        return;
      const summary = `${event.call.name}(${JSON.stringify(event.call.args).slice(0, 240)}): ${(event.result.ok ? event.result.output : (event.result.error ?? "failed")).slice(0, 600)}`;
      this.#evidence.push(summary);
      if (this.#evidence.length > 16) this.#evidence.shift();
      this.#stepCount += 1;
      if (this.#stepCount % CHECKPOINT_STEP_INTERVAL === 0 && !this.#activeReview) {
        void this.#runDelegation("checkpoint", target, "Mid-work execution checkpoint.");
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
      this.#stepCount = 0;
      this.#abortReview(true);
      return;
    }

    if (event.type === "session.finished") {
      this.#stepCount = 0;
      const runAssistant = this.#runAssistant[target];
      this.#runAssistant[target] = "";
      if (
        event.result.stopReason === "stopped" ||
        event.result.stopReason === "error" ||
        event.result.stopReason === "budget"
      ) {
        this.#abortReview(true);
        return;
      }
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
      if (!snapshot.enabled || snapshot.entries.length === 0) return undefined;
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
  ): Promise<void> {
    const twin = this.#options.twin;
    if (!twin || this.#disposed || this.#activeReview) return;
    if (this.#options.ledger.stopReason()) return;
    const generation = this.#reviewGeneration;
    const snapshot = await this.#enabledSnapshot();
    if (!snapshot || this.#disposed || this.#activeReview || generation !== this.#reviewGeneration)
      return;

    const sessionId = this.#options.sessionId();
    const controller = new AbortController();
    const corrections = this.#correctionsInRun;
    const active = { controller, sessionId, phase, corrections };
    this.#activeReview = active;
    this.#emitActivity(sessionId, {
      phase,
      state: "running",
      emotion: "calm",
      voice:
        phase === "final"
          ? "Checking the agents' summary against your standards..."
          : "Watching the agents' work in progress...",
      instructions: "",
      entryIds: [],
      corrections,
      provider: "",
      model: "",
    });

    try {
      const evidence = [...(evidenceOverride ?? this.#evidence)];
      const decision = await twin.delegate(
        {
          phase,
          userMessages: [...this.#userMessages],
          task: this.#currentTask || (this.#userMessages.at(-1) ?? "Current task"),
          directive,
          evidence,
          ...(resultText === undefined ? {} : { result: resultText }),
        },
        controller.signal,
      );
      accountTwinUsage(this.#options.ledger, decision.usage);
      if (this.#disposed || controller.signal.aborted || generation !== this.#reviewGeneration)
        return;

      if (decision.verdict === "revise") {
        const loopHit = this.#revisionLoops.observe({
          phase,
          voice: decision.voice,
          instructions: decision.instructions,
          resultText,
          lastEvidence: evidence.at(-1),
        });
        if (loopHit) {
          this.#emitActivity(sessionId, {
            phase,
            state: "exhausted",
            emotion: "calm",
            voice: loopHit.reason,
            instructions: "",
            entryIds: decision.entryIds,
            corrections,
            provider: decision.provider,
            model: decision.model,
            usage: decision.usage,
          });
          return;
        }
      }

      const nextCorrections = decision.verdict === "revise" ? corrections + 1 : corrections;
      if (decision.verdict === "revise") this.#correctionsInRun = nextCorrections;
      this.#emitActivity(sessionId, {
        phase,
        state: decision.verdict,
        emotion: decision.emotion,
        voice: decision.voice,
        instructions: decision.instructions,
        entryIds: decision.entryIds,
        corrections: nextCorrections,
        provider: decision.provider,
        model: decision.model,
        usage: decision.usage,
      });

      if (decision.verdict === "revise") {
        await this.#bargeIn(decision, phase, target);
      }
    } catch (error) {
      if (this.#disposed || controller.signal.aborted) return;
      this.#emitActivity(sessionId, {
        phase,
        state: isRepetitionError(error) ? "exhausted" : "error",
        emotion: "calm",
        voice: error instanceof Error ? error.message : String(error),
        instructions: "",
        entryIds: [],
        corrections,
        provider: error instanceof TwinInferenceError ? error.provider : "",
        model: error instanceof TwinInferenceError ? error.model : "",
        ...(error instanceof TwinInferenceError ? { usage: error.usage } : {}),
      });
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
    await this.#runDelegation(
      "final",
      target,
      "Inspect the agents' final output against my request and taste.",
      summaryText,
      evidence,
    );
  }

  async #bargeIn(
    decision: TwinDecision,
    phase: TwinDelegatePhase,
    target: "main" | "worker",
  ): Promise<void> {
    const text = twinMessageText(decision);
    if (!text) return;
    if (phase === "checkpoint") {
      if (target === "worker" && this.#options.sendToWorker) {
        await this.#options.sendToWorker({
          type: "queue.add",
          text,
          mode: "steer",
          actor: "twin",
        });
      }
      await this.#options.sendToChat({
        type: "queue.add",
        text,
        mode: "steer",
        actor: "twin",
      });
      return;
    }
    const sessionId = this.#options.sessionId();
    await this.#options.sendToChat({
      type: "run",
      ...(sessionId ? { sessionId } : {}),
      prompt: text,
      actor: "twin",
    });
  }

  #emitActivity(sessionId: string, activity: TwinActivity): void {
    this.#options.emit({
      type: "twin.activity",
      sessionId,
      activity,
    });
  }
}
