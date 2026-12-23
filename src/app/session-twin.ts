import { isHuman } from "../../shared/actor";
import type { Difficulty } from "../../shared/difficulty";
import type {
  TwinArea,
  TwinCandidate,
  TwinDecision,
  TwinDelegateInput,
  TwinEpisode,
  TwinSnapshot,
} from "../../shared/twin";
import type { TwinActivity } from "../../shared/twin-activity";
import { difficultyForTwin } from "../core/difficulty";
import type { RunBudget } from "../core/session/budget";
import type { Command, Event, RunResult, SessionEvent } from "../core/types";
import { TwinInferenceError } from "../twin/inference-error";
import { TwinRevisionLoopGuard } from "../twin/revision-loop";
import { accountTwinUsage } from "./twin-accounting";
import {
  dispatchTwinBargeIn,
  finalSummaryText,
  isRepetitionError,
  PASSIVE_CHECKPOINT_TOOLS,
  twinActivity,
  twinMessageText,
} from "./twin-dispatch";
import { TwinRecorder } from "./twin-recorder";

type TwinDelegatePhase = TwinDelegateInput["phase"];
type Target = "main" | "worker";

export interface TwinRuntime {
  get(): Promise<TwinSnapshot>;
  delegate(input: TwinDelegateInput, signal: AbortSignal): Promise<TwinDecision>;
  observe?(
    episode: TwinEpisode,
    signal?: AbortSignal,
  ): Promise<{ added: TwinCandidate[]; usage: TwinSnapshot["training"]["usage"] } | undefined>;
  release?(chatId: string): Promise<void>;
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
}

export type TwinFinalReviewOutcome =
  | { outcome: "pass" | "skip" | "exhausted" | "error" | "cancelled" }
  | { outcome: "revise" | "ask_user"; text: string };

/** Steps of real work between two looks when Twin has not asked for another pace. */
export const CHECKPOINT_STEP_INTERVAL = 6;
/** Calls that steer the work or report on it, but are not the work. */
const CONTROL_TOOLS = new Set(["worker", "done", "criterion", "ask_talker"]);

interface Look {
  phase: TwinDelegatePhase;
  target: Target;
  directive: string;
  result?: string;
  /** Called once Twin has started looking, or at once when it will not. */
  started?: () => void;
}

/** Follows one chat for Twin: when to wake it, what to hand over, where its words go. */
export class SessionTwinDriver {
  readonly #options: SessionTwinDriverOptions;
  readonly #userMessages: string[] = [];
  readonly #recorder = new TwinRecorder();
  readonly #runAssistant: Record<Target, string> = { main: "", worker: "" };
  readonly #revisionLoops = new TwinRevisionLoopGuard();
  #lastWorkerAssistant = "";
  #currentTask = "";
  #difficulty: Difficulty = "standard";
  #areas: TwinArea[] = [];
  #since: string | undefined;
  #steps = 0;
  #nextLookAt = CHECKPOINT_STEP_INTERVAL;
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
    for (const event of history) this.#replay(event);
  }

  note(event: Event): void {
    if (this.#disposed || !this.#options.twin) return;
    this.#noteDifficulty(event);
    const words = humanWords(event);
    if (words !== undefined) {
      this.#remember(words);
      this.#learn(this.#recorder.human(this.#options.sessionId(), words));
      if (event.type === "session.started") {
        this.#mainInternal = false;
        this.#mainUsedWorker = false;
      }
      if (this.#isWorkerActive()) return;
      this.#abortReview();
      this.#revisionLoops.reset();
      if (event.type !== "session.started") return;
      this.#correctionsInRun = 0;
      this.#runAssistant.main = "";
      this.#runAssistant.worker = "";
      this.#lastWorkerAssistant = "";
      void this.#prepare();
      return;
    }
    if (event.type === "worker.event") this.#noteInnerEvent(event.event, "worker");
    else this.#noteInnerEvent(event, "main");
  }

  /** Starts the last look at finished work. Resolves once it runs; nobody waits for its verdict. */
  beginWorkerFinal(result: RunResult): Promise<void> {
    const summary = finalSummaryText(result.summary, this.#lastWorkerAssistant);
    this.#lastWorkerAssistant = "";
    return new Promise((started) => {
      void this.#final(summary, "worker", started);
    });
  }

  /** Whether Twin will judge the final result, so nobody else has to. */
  async reviews(): Promise<boolean> {
    return !this.#disposed && (await this.#enabledSnapshot()) !== undefined;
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
    void this.#options.twin?.release?.(this.#options.sessionId()).catch(() => undefined);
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

  #noteDifficulty(event: Event): void {
    const inner = event.type === "worker.event" ? event.event : event;
    if (inner.type === "session.started" && inner.difficulty) this.#difficulty = inner.difficulty;
  }

  #remember(words: string): void {
    this.#userMessages.push(words.slice(0, 16_000));
    if (this.#userMessages.length > 16) this.#userMessages.shift();
    this.#currentTask = words.slice(0, 16_000);
  }

  /** Rebuilds what a live session would know. Its episodes were learned when they happened. */
  #replay(event: Event): void {
    this.#noteDifficulty(event);
    const words = humanWords(event);
    if (words !== undefined) {
      this.#remember(words);
      this.#recorder.human(this.#options.sessionId(), words);
      return;
    }
    const inner = event.type === "worker.event" ? event.event : event;
    if (inner.type === "tool.finished" && !CONTROL_TOOLS.has(inner.call.name))
      this.#recorder.step(inner.call.name, inner.call.args);
    else if (inner.type === "message.finished" && inner.text.trim())
      this.#recorder.reply(inner.text);
    else if (inner.type === "session.finished") this.#recorder.finish();
  }

  #learn(episodes: readonly TwinEpisode[]): void {
    const observe = this.#options.twin?.observe;
    if (!observe) return;
    for (const episode of episodes)
      void observe
        .call(this.#options.twin, episode)
        .then((result) => {
          if (result && !this.#disposed) accountTwinUsage(this.#options.ledger, result.usage);
        })
        .catch((error: unknown) => {
          if (error instanceof TwinInferenceError && !this.#disposed)
            accountTwinUsage(this.#options.ledger, error.usage);
        });
  }

  #noteInnerEvent(event: SessionEvent, target: Target): void {
    switch (event.type) {
      case "session.started":
        this.#runAssistant[target] = "";
        if (target === "worker") this.#workerActive = true;
        else {
          this.#mainInternal = Boolean(event.internal);
          this.#mainUsedWorker = false;
        }
        return;
      case "tool.started":
        if (target === "main" && event.call.name === "worker") this.#mainUsedWorker = true;
        return;
      case "question.requested":
        this.#recorder.asked(event.question);
        return;
      case "question.resolved":
        this.#learn(this.#recorder.answered(this.#options.sessionId(), event.resolution));
        return;
      case "tool.finished":
        if (target === "main" && event.call.name === "worker") this.#mainUsedWorker = true;
        if (CONTROL_TOOLS.has(event.call.name)) return;
        this.#recorder.step(event.call.name, event.call.args);
        if (PASSIVE_CHECKPOINT_TOOLS.has(event.call.name)) return;
        this.#steps += 1;
        if (this.#steps >= this.#nextLookAt && !this.#activeReview) void this.#checkpoint(target);
        return;
      case "message.finished":
        if (!event.text.trim()) return;
        this.#runAssistant[target] = event.text;
        this.#recorder.reply(event.text);
        return;
      case "run.interrupted":
        if (target === "worker") this.#workerActive = false;
        this.#abortReview(true);
        return;
      case "session.finished":
        this.#finished(event.result, target);
    }
  }

  #finished(result: RunResult, target: Target): void {
    const reply = this.#runAssistant[target];
    this.#runAssistant[target] = "";
    if (target === "worker") {
      this.#workerActive = false;
      this.#lastWorkerAssistant = reply;
    }
    const waiting =
      target === "main" && (this.#isWorkerActive() || this.#mainUsedWorker || this.#mainInternal);
    if (!waiting) this.#learn(this.#recorder.finish());
    if (["stopped", "error", "budget"].includes(result.stopReason)) {
      this.#abortReview(true);
      return;
    }
    // A Worker's result goes through acceptance first; its owner calls `beginWorkerFinal`.
    if (target === "worker" || waiting) return;
    if (result.stopReason === "done" || result.stopReason === "end")
      void this.#final(finalSummaryText(result.summary, reply), "main").then((review) =>
        this.#options.onMainFinal?.(result, review),
      );
  }

  /** Before the work takes shape: what I have corrected in this kind of work before. */
  async #prepare(): Promise<void> {
    const snapshot = await this.#enabledSnapshot();
    // With an empty library there is nothing to say that the task itself does not say.
    if (!snapshot?.entries.length) return;
    await this.#look({
      phase: "prepare",
      target: this.#isWorkerActive() ? "worker" : "main",
      directive: "I have just given this task. The agent is starting on it right now.",
    });
  }

  async #checkpoint(target: Target): Promise<void> {
    const seen = this.#steps;
    this.#nextLookAt = seen + CHECKPOINT_STEP_INTERVAL;
    await this.#look({ phase: "checkpoint", target, directive: "Work is under way." });
  }

  #final(result: string, target: Target, started?: () => void): Promise<TwinFinalReviewOutcome> {
    this.#abortReview();
    return this.#look({
      phase: "final",
      target,
      directive: "The agent says it is done. Check the result itself.",
      result: result.slice(0, 24_000),
      ...(started ? { started } : {}),
    });
  }

  async #enabledSnapshot(): Promise<TwinSnapshot | undefined> {
    try {
      const snapshot = await this.#options.twin?.get();
      return snapshot?.enabled ? snapshot : undefined;
    } catch {
      return undefined;
    }
  }

  async #look(look: Look): Promise<TwinFinalReviewOutcome> {
    const { phase, started } = look;
    const twin = this.#options.twin;
    const generation = this.#reviewGeneration;
    const free = () =>
      !this.#disposed && !this.#activeReview && generation === this.#reviewGeneration;
    if (
      !twin ||
      !free() ||
      this.#options.ledger.stopReason() ||
      !(await this.#enabledSnapshot()) ||
      !free()
    ) {
      started?.();
      return { outcome: "skip" };
    }
    const sessionId = this.#options.sessionId();
    const controller = new AbortController();
    const corrections = this.#correctionsInRun;
    const active = { controller, sessionId, phase, corrections };
    this.#activeReview = active;
    this.#emitActivity(sessionId, twinActivity(phase, "running", corrections));
    started?.();
    const gone = () =>
      this.#disposed || controller.signal.aborted || generation !== this.#reviewGeneration;
    try {
      const decision = await this.#decide(twin, look, controller.signal, gone);
      if (!decision) return { outcome: "cancelled" };
      if (decision.verdict === "revise") {
        const loopHit = this.#revisionLoops.observe({
          phase,
          voice: decision.voice,
          instructions: decision.instructions,
          resultText: look.result,
          lastEvidence: this.#recorder.lastStep(),
        });
        if (loopHit) {
          this.#emitDecision(phase, "exhausted", decision, corrections, loopHit.reason);
          return { outcome: "exhausted" };
        }
        this.#correctionsInRun = corrections + 1;
      }
      this.#emitDecision(phase, decision.verdict, decision, this.#correctionsInRun);
      const text = twinMessageText(decision);
      if (decision.verdict === "revise") {
        await dispatchTwinBargeIn(decision, phase, this.#workTarget(look.target), this.#options);
        return { outcome: "revise", text };
      }
      return decision.verdict === "ask_user" ? { outcome: "ask_user", text } : { outcome: "pass" };
    } catch (error) {
      if (gone()) return { outcome: "cancelled" };
      const exhausted = isRepetitionError(error);
      const failure = error instanceof TwinInferenceError ? error : undefined;
      if (failure) accountTwinUsage(this.#options.ledger, failure.usage);
      this.#emitActivity(
        sessionId,
        twinActivity(phase, exhausted ? "exhausted" : "error", corrections, {
          voice: (error instanceof Error ? error.message : String(error)).slice(0, 4000),
          ...(failure
            ? { provider: failure.provider, model: failure.model, usage: failure.usage }
            : {}),
        }),
      );
      return { outcome: exhausted ? "exhausted" : "error" };
    } finally {
      if (this.#activeReview === active) this.#activeReview = undefined;
    }
  }

  /** The agent works on while Twin looks, so a remark about old steps is checked once more. */
  async #decide(
    twin: TwinRuntime,
    look: Look,
    signal: AbortSignal,
    gone: () => boolean,
  ): Promise<TwinDecision | undefined> {
    let directive = look.directive;
    for (let confirming = false; ; confirming = true) {
      const steps = this.#steps;
      const at = new Date().toISOString();
      const decision = await twin.delegate(
        {
          phase: look.phase,
          userMessages: [...this.#userMessages],
          task: this.#currentTask || "Current task",
          directive: [directive, difficultyForTwin(this.#difficulty)].filter(Boolean).join("\n\n"),
          chatId: this.#options.sessionId(),
          ...(look.result === undefined ? {} : { result: look.result }),
          ...(this.#since ? { since: this.#since } : {}),
          ...(this.#areas.length ? { areas: this.#areas } : {}),
        },
        signal,
      );
      accountTwinUsage(this.#options.ledger, decision.usage);
      if (gone()) return undefined;
      this.#since = at;
      if (decision.areas?.length) this.#areas = decision.areas;
      this.#nextLookAt = this.#steps + (decision.lookAgainAfter ?? CHECKPOINT_STEP_INTERVAL);
      const moved = this.#steps - steps;
      if (decision.verdict !== "revise" || look.phase !== "checkpoint" || !moved || confirming)
        return decision;
      directive = [
        `The agent took ${moved} more step(s) while you were looking.`,
        "Look at them. If what bothered you is already fixed or no longer matters, pass.",
        "Otherwise answer again, adjusted to how things stand now. You wanted to say:",
        twinMessageText(decision).slice(0, 9000),
      ].join("\n");
    }
  }

  /** Work may have moved to the Worker, or come back, while Twin was looking. */
  #workTarget(planned: Target): Target {
    return this.#isWorkerActive() ? "worker" : planned === "worker" ? "main" : planned;
  }

  #emitDecision(
    phase: TwinDelegatePhase,
    state: TwinActivity["state"],
    decision: TwinDecision,
    corrections: number,
    voice = decision.voice,
  ): void {
    this.#emitActivity(
      this.#options.sessionId(),
      twinActivity(phase, state, corrections, {
        emotion: decision.emotion,
        voice,
        instructions: state === "exhausted" ? "" : decision.instructions,
        entryIds: decision.entryIds,
        provider: decision.provider,
        model: decision.model,
        usage: decision.usage,
      }),
    );
  }

  #emitActivity(sessionId: string, activity: TwinActivity): void {
    this.#options.emit({ type: "twin.activity", sessionId, activity });
  }
}

/** Text a person typed into this chat, never Twin's own or the harness's. */
function humanWords(event: Event): string | undefined {
  if (event.type === "steer.applied") return isHuman(event.actor) ? event.text : undefined;
  if (event.type !== "session.started") return undefined;
  const { internal, resumed, continuation, role, actor, prompt } = event;
  return internal || resumed || continuation || role === "worker" || !isHuman(actor)
    ? undefined
    : prompt;
}
