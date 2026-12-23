import { doneData, toolAction } from "../agent";
import type { MessageActor, MessageImage } from "../message-types";
import { nextId, nowIso } from "../run-helpers";
import { applyToolExplanation } from "../tool-presentation";
import type {
  AgentRunResult,
  AgentToolCall,
  AgentToolResult,
  DiffFile,
  IconName,
  NoticeItem,
  PendingToolCall,
  RunAction,
  TerminalLine,
  ThreadItem,
} from "../types";
import { CompactionRows } from "./compaction-rows.svelte";
import { isInternalCoordinationTool } from "./internal-tools";
import {
  appendAnswerText,
  appendTerminalOutput,
  createAnswerTracker,
  currentAnswer,
  hasCheckpoint,
  recordFileDiff,
  resetAnswerTracker,
  resetStreamingAnswer,
  settleMainAnswer,
  userMessage,
} from "./thread-artifacts";
import * as reasoningState from "./thread-reasoning";
import type { ContinuationSnapshot, ImageProgress, RunSegment, RunSource } from "./thread-segments";
import * as seg from "./thread-segments";

/**
 * The visible thread of the task on screen, built from its events: user messages, unified
 * activity runs with turns and tool calls, answers, approval cards and notices. Live events
 * and a replayed log go through the same methods, using the original event times.
 */
export class ThreadView {
  items = $state<ThreadItem[]>([]);
  changeFiles = $state<DiffFile[]>([]);
  terminalLines = $state<TerminalLine[]>([]);
  pendingCalls = $state<PendingToolCall[]>([]);
  #restoring = false;
  #actionNotices: NoticeItem[] = [];

  get restoring(): boolean {
    return this.#restoring;
  }
  set restoring(value: boolean) {
    this.#restoring = value;
    if (!value) seg.refreshLiveSegments(this.#segments);
  }

  #answer = createAnswerTracker();
  #currentPrompt = "";
  #runStarted = 0;
  #runHasSegment = false;
  #pendingTurn: Record<RunSource, { turn?: number | undefined; timestamp: number }> = {
    main: { timestamp: 0 },
    worker: { timestamp: 0 },
  };
  #reasoning = reasoningState.createReasoningTracker();
  #activeSegment: RunSegment | null = null;
  #segments: RunSegment[] = [];
  #actionOwner = new Map<string, RunSegment>();
  #allActions = new Map<string, RunAction>();
  #explanations = new Map<string, string>();
  #files = new Map<string, DiffFile>();
  #ignoredCallIndices = new Set<number>();
  #continuationSnapshot: ContinuationSnapshot | null = null;
  readonly compactions = new CompactionRows((at) =>
    seg.sealIdleSegment(this.#activeSegment, this.restoring, at),
  );
  get hasAnswer(): boolean {
    return this.#answer.index !== null;
  }

  clear(): void {
    this.items = [];
    this.compactions.clear();
    this.#actionNotices = [];
    this.resetSession();
  }

  resetRun(preservePrompt = false, preserveWorkerSegment = false): void {
    resetAnswerTracker(this.#answer);
    this.#continuationSnapshot = null;
    this.#runHasSegment = false;
    this.#runStarted = 0;
    this.#ignoredCallIndices.clear();
    this.pendingCalls = [];
    this.#pendingTurn.main = { timestamp: 0 };
    reasoningState.clearReasoningSource(this.#reasoning, "main");
    if (!preserveWorkerSegment) {
      this.#activeSegment = null;
      this.#pendingTurn.worker = { timestamp: 0 };
      reasoningState.clearReasoningSource(this.#reasoning, "worker");
    }
    if (!preservePrompt) this.#currentPrompt = "";
  }
  resetSession(): void {
    this.#segments = [];
    this.#actionOwner.clear();
    this.#allActions.clear();
    this.#explanations.clear();
    this.resetRun();
    this.clearFiles();
    this.terminalLines = [];
  }
  clearFiles(): void {
    this.#files = new Map();
    this.changeFiles = [];
  }

  beginRun(
    prompt: string | null,
    at?: string,
    timestamp = Date.now(),
    actor?: MessageActor,
    preserveWorkerSegment = false,
    images?: MessageImage[],
  ): void {
    this.resetRun(prompt === null, preserveWorkerSegment);
    this.#runStarted = timestamp;
    if (prompt === null) return;
    this.#currentPrompt = prompt;
    this.push(userMessage(prompt, at, actor, images));
  }

  /** Continues the active run seamlessly without adding a user message to the thread. */
  continueRun(timestamp = Date.now(), optimistic = false, source: RunSource = "main"): void {
    const last = this.items.at(-1);
    const segment =
      last?.kind === "run" ? this.#segments.find((entry) => entry.item === last) : undefined;
    if (segment) {
      this.#continuationSnapshot = seg.reactivateSegment(segment, source, timestamp, optimistic);
      this.#activeSegment = segment;
      if (source === "main") this.#runHasSegment = true;
      reasoningState.clearReasoningSource(this.#reasoning, source);
      resetAnswerTracker(this.#answer);
      this.#ignoredCallIndices.clear();
      this.pendingCalls = [];
      return;
    }
    this.resetRun(true);
    this.#runStarted = timestamp;
  }

  /** Reverts an optimistic continuation when the send fails or Worker takes over instead. */
  abortContinuation(): void {
    const snap = this.#continuationSnapshot;
    if (!snap) return;
    this.#continuationSnapshot = null;
    seg.restoreContinuationSnapshot(snap);
    this.#activeSegment = snap.segment;
  }

  /** The core started the run this window sent: the message is already on screen. */
  startClock(timestamp = Date.now()): void {
    this.#continuationSnapshot = null;
    const segment = this.#activeSegment;
    this.#runStarted = timestamp - (segment?.elapsedMs ?? 0);
    if (!segment?.item.summary.live) return;
    segment.startedAt = this.#runStarted;
    segment.item.summary = { ...segment.item.summary, startedAt: segment.startedAt };
  }

  /** Only the latest notice offers to continue: a new run settles the older ones. */
  settleNotices(): void {
    for (const item of this.#actionNotices) delete item.action;
    this.#actionNotices = [];
  }

  push(item: ThreadItem): void {
    this.items.push(item);
    const stored = this.items[this.items.length - 1];
    if (stored?.kind === "notice" && stored.action) this.#actionNotices.push(stored);
  }

  turnStarted(index: number, timestamp = Date.now(), source: RunSource = "main"): void {
    if (source === "main") {
      this.#ignoredCallIndices.clear();
      this.pendingCalls = [];
    }
    reasoningState.clearReasoningSource(this.#reasoning, source);
    const segment = this.#currentSegmentFor(source, true);
    if (segment) {
      seg.startSegmentTurn(segment, source, index, timestamp);
      this.#pendingTurn[source] = { timestamp };
    } else {
      this.#pendingTurn[source] = { turn: index, timestamp };
    }
  }

  reasoningDelta(text: string, timestamp = Date.now(), source: RunSource = "main"): void {
    const segment = reasoningState.appendTurnReasoning(
      this.#reasoning,
      source,
      text,
      timestamp,
      (src, ts) => this.#ensureSegment(src, ts),
    );
    if (!this.restoring)
      seg.refreshReasoningSegment(segment, segment.item.summary.live ?? true, timestamp);
  }

  stopReasoning(timestamp?: number, source: RunSource = "main", persistentBoundary = false): void {
    const result = reasoningState.endTurnReasoning(
      this.#reasoning,
      this.items,
      source,
      this.#currentSegmentFor(source, false),
      this.restoring,
      timestamp,
      persistentBoundary,
    );
    if (result && !result.sealed) this.#refresh(result.segment, timestamp);
  }

  progressToolCall(index: number, name?: string, delta?: string, timestamp?: number): boolean {
    if (isInternalCoordinationTool(name)) {
      this.#ignoredCallIndices.add(index);
      return false;
    }
    if (this.#ignoredCallIndices.has(index)) return false;
    this.stopReasoning(timestamp);
    this.pendingCalls = seg.upsertPendingCall(this.pendingCalls, index, name, delta);
    return true;
  }

  appendText(text: string, timestamp?: number): void {
    this.stopReasoning(timestamp, "main", true);
    appendAnswerText(this.items, this.#answer, text, (entry) => this.push(entry));
  }

  messageReset(source: RunSource = "main", reason?: string): void {
    if (source === "main") {
      this.#ignoredCallIndices.clear();
      this.pendingCalls = [];
      resetStreamingAnswer(this.items, this.#answer);
    }
    if (reason === "completion_deferred") return;
    const reset = reasoningState.resetTurnReasoning(
      this.#reasoning,
      source,
      this.#currentSegmentFor(source, false),
    );
    if (!reset) return;
    if (!reset.empty) {
      this.#refresh(reset.segment);
      return;
    }
    this.#activeSegment = seg.removeRunSegment(
      this.items,
      this.#segments,
      reset.segment,
      this.#answer,
      this.#activeSegment,
    );
  }

  finishMessage(
    text: string,
    reasoning: string,
    toolCalls: AgentToolCall[],
    summary?: string,
    timestamp?: number,
    reasoningStartedAt?: number,
    source: RunSource = "main",
  ): void {
    const reasoned = reasoningState.finishTurnReasoning(
      this.#reasoning,
      this.items,
      source,
      reasoning,
      this.restoring,
      (src, ts) => this.#ensureSegment(src, ts),
      timestamp,
      reasoningStartedAt,
    );
    if (reasoned && !reasoned.sealed) this.#refresh(reasoned.segment, timestamp);
    if (source === "main") {
      settleMainAnswer(this.items, this.#answer, text, summary, (entry) => this.push(entry));
      this.#ignoredCallIndices.clear();
      this.pendingCalls = [];
    }
    const missingCalls = toolCalls.filter(
      (call) => !isInternalCoordinationTool(call.name) && !this.#allActions.has(call.id),
    );
    if (missingCalls.length === 0) return;
    const segment = this.#ensureSegment(source, timestamp ?? Date.now());
    for (const call of missingCalls) {
      const action = $state(toolAction(call));
      this.#registerAction(segment, source, action);
    }
    this.#refresh(segment, timestamp);
  }

  startTool(call: AgentToolCall, source: RunSource = "main", timestamp = Date.now()): RunAction {
    this.stopReasoning(timestamp, source);
    const existing = this.#allActions.get(call.id);
    if (existing) {
      existing.running = true;
      const owner = this.#actionOwner.get(call.id);
      if (owner) this.#refresh(owner, timestamp);
      if (source === "main") this.pendingCalls = [];
      return existing;
    }
    const segment = this.#ensureSegment(source, timestamp);
    const explanation = this.#explanations.get(call.id);
    const started = $state(
      Object.assign(toolAction(call), { running: true, ...(explanation ? { explanation } : {}) }),
    );
    this.#registerAction(segment, source, started);
    if (source === "main") this.pendingCalls = [];
    this.#refresh(segment, timestamp);
    return started;
  }

  explainTool(callId: string, explanation: string): void {
    if (
      !applyToolExplanation(this.#explanations, this.#allActions, this.items, callId, explanation)
    )
      return;
    const owner = this.#actionOwner.get(callId);
    if (owner) this.#refresh(owner);
  }

  toolOutput(callId: string, text: string, image?: ImageProgress): void {
    const action = this.#allActions.get(callId);
    if (!action) return;
    // Action is reactive ($state) and shared with summary.list and turns; mutate detail in place.
    seg.appendActionOutput(action, text, image);
  }

  /** Syncs a single action (e.g. a subagent task call) in O(1) via segment ownership maps. */
  syncAction(callId: string, action: RunAction): boolean {
    const reactive = $state(action);
    const owner = this.#actionOwner.get(callId);
    let updated = false;
    if (owner) {
      this.#allActions.set(callId, reactive);
      updated = seg.syncSegmentAction(owner, callId, reactive);
    }
    return seg.syncWorkerAction(this.items, callId, reactive) || updated;
  }

  /** Returns the finished action; `checkpoint` says the call saved a checkpoint. */
  finishTool(
    call: AgentToolCall,
    result: AgentToolResult,
    source: RunSource = "main",
    timestamp = Date.now(),
  ): { action: RunAction; checkpoint: boolean } {
    const owner = this.#actionOwner.get(call.id) ?? this.#ensureSegment(source, timestamp);
    const explanation =
      this.#explanations.get(call.id) ?? this.#allActions.get(call.id)?.explanation;
    const action = $state(
      Object.assign(
        toolAction(call, result, result.durationMs ?? 0),
        explanation ? { explanation } : {},
      ),
    );
    this.#registerAction(owner, source, action);
    this.recordResult(result, owner);
    const done = doneData(result);
    if (done) owner.done = done;
    this.#refresh(owner, timestamp);
    return { action, checkpoint: hasCheckpoint(result) };
  }

  recordResult(result: AgentToolResult, segment?: RunSegment): void {
    if (recordFileDiff(this.#files, result)) this.changeFiles = [...this.#files.values()];
    if (segment) recordFileDiff(segment.files, result);
    const lines = appendTerminalOutput(this.terminalLines, result);
    if (lines) this.terminalLines = lines;
  }

  /** An inline lifecycle note inside the run, such as a fallback model. */
  note(
    icon: IconName,
    label: string,
    meta: string,
    output: string,
    source: RunSource = "main",
  ): void {
    const action = $state<RunAction>({ id: nextId("note"), icon, label, meta, duration: "" });
    if (output) action.detail = { output };
    const segment = this.#ensureSegment(source);
    this.#registerAction(segment, source, action);
    this.#refresh(segment);
  }

  resolveApproval(
    id: string,
    choice: "allow_once" | "allow_session" | "allow_always" | "deny",
    by: "user" | "timeout" | "aborted" | "policy" | "persistence",
  ): void {
    seg.resolveThreadApproval(this.items, id, choice, by);
  }

  interruptTools(): void {
    this.compactions.lost();
    seg.interruptLiveSegments(this.#segments);
  }

  /** Settles Talker's active answer and reasoning while keeping a running Worker's trace live. */
  finishTalkerTurn(timestamp?: number): void {
    this.#answer.finished = true;
    this.stopReasoning(timestamp, "main");
    reasoningState.clearReasoningSource(this.#reasoning, "main");
    seg.settleTalkerAnswer(
      currentAnswer(this.items, this.#answer),
      this.items,
      this.#activeSegment,
      this.restoring,
      timestamp,
    );
    this.pendingCalls = [];
    this.#ignoredCallIndices.clear();
  }

  /** Closes all live segments belonging to the execution engine without injecting prose answers. */
  finishWorkerRun(stopReason: AgentRunResult["stopReason"], timestamp?: number): void {
    seg.closeLiveSegments(this.#segments, { stopReason, restoring: this.restoring, timestamp });
    this.#pendingTurn.worker = { timestamp: 0 };
    reasoningState.clearReasoningSource(this.#reasoning, "worker");
  }

  finishRun(result: AgentRunResult, timestamp?: number): void {
    this.#continuationSnapshot = null;
    this.compactions.settle();
    reasoningState.clearAllReasoning(this.#reasoning);
    seg.finalizeRunAnswer(
      currentAnswer(this.items, this.#answer),
      this.#activeSegment,
      result.summary,
      result.stopReason === "error",
      (text) => this.push({ kind: "answer", id: nextId("ans"), text, at: nowIso() }),
    );
    seg.closeLiveSegments(this.#segments, {
      stopReason: result.stopReason,
      restoring: this.restoring,
      timestamp,
    });
    this.#ignoredCallIndices.clear();
    this.pendingCalls = [];
  }

  #currentSegmentFor(_source: RunSource, allowSplit: boolean): RunSegment | null {
    const active = this.#activeSegment;
    if (!active?.item.summary.live) return null;
    if (allowSplit && seg.hasInterveningDialogue(this.items, active)) return null;
    return active;
  }

  #ensureSegment(source: RunSource, timestamp = Date.now()): RunSegment {
    const current = this.#currentSegmentFor(source, true);
    if (current) {
      this.#flushPendingTurn(current, source);
      return current;
    }
    seg.sealIdleSegment(this.#activeSegment, this.restoring, timestamp);
    const segment = seg.openRunSegment({
      items: this.items,
      segments: this.#segments,
      source,
      prompt: this.#currentPrompt,
      runStarted: this.#runStarted,
      runHasSegment: this.#runHasSegment,
      pending: this.#pendingTurn[source],
      answer: this.#answer,
      timestamp,
      push: (entry) => this.push(entry),
    });
    if (source === "main") this.#runHasSegment = true;
    this.#activeSegment = segment;
    this.#flushPendingTurn(segment, source);
    return segment;
  }

  #flushPendingTurn(segment: RunSegment, source: RunSource): void {
    const pending = this.#pendingTurn[source];
    if (pending.turn === undefined) return;
    seg.startSegmentTurn(segment, source, pending.turn, pending.timestamp);
    pending.turn = undefined;
  }

  #registerAction(segment: RunSegment, source: RunSource, action: RunAction): void {
    this.#allActions.set(action.id, action);
    this.#actionOwner.set(action.id, segment);
    seg.setSegmentAction(segment, source, action);
  }

  #refresh(segment: RunSegment, timestamp?: number): void {
    if (!this.restoring) seg.refreshSegment(segment, segment.item.summary.live ?? true, timestamp);
  }
}
