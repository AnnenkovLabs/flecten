import type { HookRun } from "../../../../shared/hooks";
import type { InlineImage } from "../../../../shared/inline-images";
import {
  newerSessionState,
  type SessionState,
  SessionStateSchema,
} from "../../../../shared/session-state";
import type { QueuedMessage } from "../composer/types";
import { ContextMeter } from "../context-meter.svelte";
import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";
import { clearRetry, type Retry, setRetry } from "../retry-status.svelte";
import { retryLabel } from "../run-errors";
import { uniqueId } from "../run-helpers";
import type { Phase } from "../run-machine";
import { toast } from "../toast.svelte";
import type { AgentBudget, AgentEvent, AgentInfo, AgentJob } from "../types";
import { applyContextUsage, unifiedContextView } from "./context-view";
import { createViewDeltaBatcher, type DeltaBatcher, tryBatchMainDelta } from "./delta-batcher";
import { isInternalCoordinationTool } from "./internal-tools";
import * as notices from "./notices";
import { ProgressView } from "./progress.svelte";
import { QuestionsView } from "./questions.svelte";
import { SubagentsView } from "./subagents.svelte";
import { ThreadView } from "./thread.svelte";
import { conversationUsage, emptyTokenUsage, tokenUsageEvent } from "./token-usage";
import { TwinView } from "./twin-view.svelte";
import * as viewEvents from "./view-worker-event";
import { WorkerView } from "./worker.svelte";
export type SessionEvent = Extract<AgentEvent, { sessionId: string }>;
export type ErrorEvent = Extract<AgentEvent, { type: "error" }>;
export interface ViewHooks {
  /** A tool call saved a checkpoint: the history pane reloads. */
  checkpointSaved(): void;
}
export class TaskView {
  state = $state<SessionState | null>(null);
  pendingSend = $state(false);
  #disconnected = $state(false);
  isTalker = $state(false);
  live = $state(false);
  #liveLabel = $state<MessageKey>("Working");
  #retryKind = $state<string | null>(null);
  title = $state("");
  hookRuns = $state<HookRun[]>([]);
  queued = $state<QueuedMessage[]>([]);
  dispatched = $state<import("../message-types").UserMessageItem[]>([]);
  #jobs = $state<AgentJob[]>([]);
  get jobs() {
    return [...this.#jobs, ...this.worker.jobs];
  }
  budget = $state<AgentBudget | null>(null);
  taskBudget = $state<AgentBudget | null>(null);
  readonly context = new ContextMeter();
  readonly workerContext = new ContextMeter();
  #usage = $state(emptyTokenUsage());
  get usage() {
    return conversationUsage(this.#usage, this.worker.usage);
  }
  contextView(fallbackWindow: number) {
    return unifiedContextView(
      this.isTalker,
      this.context,
      this.workerContext,
      fallbackWindow,
      this.usage,
      this.thread.compactions,
    );
  }
  readonly thread = new ThreadView();
  readonly progress = new ProgressView();
  readonly questions = new QuestionsView();
  readonly worker = new WorkerView(this.thread, this.questions);
  readonly twin = new TwinView();
  readonly subagents = new SubagentsView();
  lastPrompt = "";
  readonly #hooks: ViewHooks;
  #ownRetry = $state<Retry>({ until: 0, kind: "" });
  readonly retry: Retry;
  /** The run on screen was sent from this window: its state is already projected. */
  #localStart: notices.LocalStart | null = null;
  #retiredEpochs = new Set<string>();
  #deliveredQueueIds = new Set<string>();
  readonly #deltas: DeltaBatcher;
  generation = 0;
  constructor(hooks: ViewHooks, retry?: Retry) {
    this.#hooks = hooks;
    this.retry = retry ?? this.#ownRetry;
    this.#deltas = createViewDeltaBatcher(this.thread, this.subagents, (ids) =>
      this.#syncSubagents(ids),
    );
  }
  flush(): void {
    this.#deltas.flush();
  }
  get phase(): Phase {
    return this.state?.phase ?? "idle";
  }
  get busy(): boolean {
    if (this.#disconnected) return false;
    if (this.thread.compactions.running) return true;
    return (
      this.twin.busy || this.worker.running || this.pendingSend || (this.state?.running ?? false)
    );
  }
  get stopping(): boolean {
    return this.busy && (this.worker.stopping || (this.state?.stopRequested ?? false));
  }
  get resumable(): boolean {
    return (
      !this.busy &&
      (this.phase === "stopped" ||
        this.phase === "failed" ||
        this.state?.interrupted === true ||
        this.worker.resumable)
    );
  }
  get liveLabel(): string {
    return this.stopping
      ? t("Waiting for the step to finish")
      : this.#retryKind
        ? retryLabel(this.#retryKind)
        : t(this.#liveLabel);
  }
  set liveLabel(label: MessageKey) {
    this.#retryKind = null;
    this.#liveLabel = label;
  }
  reset(title = ""): void {
    this.#deltas.clear();
    viewEvents.resetTaskView(this, title);
    this.#retiredEpochs.clear();
    this.#deliveredQueueIds.clear();
    this.#disconnected = false;
    this.#jobs = [];
    this.#localStart = null;
    this.#usage = emptyTokenUsage();
  }
  begin(prompt: string, inlineImages?: readonly InlineImage[], giveBack?: () => void): string {
    return this.#begin(viewEvents.beginTaskPrompt(this, prompt, inlineImages), giveBack);
  }
  beginContinuation(): string {
    this.thread.continueRun(Date.now(), true);
    return this.#begin();
  }
  #begin(messageId?: string, giveBack?: () => void): string {
    const clientId = uniqueId("c");
    this.#localStart = { clientId, ...(messageId ? { messageId } : {}), giveBack };
    this.pendingSend = this.live = true;
    this.liveLabel = "Thinking";
    return clientId;
  }
  /** Command refusals can arrive late, after navigation or even after a retry. */
  failed(text: string, code: string, clientId = this.#localStart?.clientId): void {
    if (!clientId || clientId !== this.#localStart?.clientId) return;
    const { messageId, giveBack } = this.#localStart;
    giveBack?.();
    if (messageId) this.thread.items = this.thread.items.filter((item) => item.id !== messageId);
    else this.thread.abortContinuation();
    this.#localStart = null;
    this.pendingSend = false;
    this.live = this.state?.running ?? false;
    this.liveLabel = "Error";
    this.thread.pendingCalls = [];
    this.thread.push({ ...notices.threadError(text, code), returned: !!giveBack });
  }
  upsertJob(job: AgentJob): void {
    const others = this.#jobs.filter((entry) => entry.id !== job.id);
    this.#jobs = [job, ...others].sort((left, right) => right.startedAt - left.startedAt);
  }
  /** Rebuilds the thread from stored and replayed events without toasts. */
  restore(events: readonly AgentEvent[]): void {
    this.#deltas.clear();
    this.thread.restoring = true;
    try {
      for (const event of events) {
        if (event.type === "error") this.error(event);
        else if ("sessionId" in event && typeof event.sessionId === "string")
          this.apply(event as SessionEvent);
      }
    } finally {
      this.thread.restoring = false;
      this.#syncSubagents();
    }
  }
  /** The core's view of the task after a rebuild: queue, jobs, budget and live approvals. */
  attach(info: AgentInfo | undefined): void {
    viewEvents.attachViewInfo(this, info);
  }

  applyState(input: SessionState): void {
    this.#deltas.flush();
    const state = SessionStateSchema.parse(input);
    if (!newerSessionState(this.state, state, this.#retiredEpochs)) return;
    if (this.state && this.state.epoch !== state.epoch) this.#retiredEpochs.add(this.state.epoch);
    this.state = state;
    if (state.running) this.pendingSend = false;
    this.#disconnected = false;
    this.queued = notices.pendingQueueItems(state);
    this.dispatched = notices.dispatchedQueueMessages(state, this.#deliveredQueueIds);
    this.#jobs = state.jobs;
    notices.syncThreadApprovals(this.thread.items, state, (item) => this.thread.push(item));
    this.questions.syncState(state, state.sessionId);
    this.live = this.pendingSend || state.running;
    if (state.approvals.length > 0) this.liveLabel = "Awaiting approval";
    else if ((state.questions?.length ?? 0) > 0) this.liveLabel = "Waiting for your answer";
  }
  coreLost(): void {
    this.#deltas.flush();
    this.thread.pendingCalls = [];
    this.thread.interruptTools();
    this.live = false;
    this.pendingSend = false;
    this.#localStart = null;
    this.progress.reset();
    this.worker.disconnected();
    this.twin.disconnected();
    this.#interruptSubagents();
    this.#disconnected = true;
    this.liveLabel = "Core restarting";
  }
  error(event: ErrorEvent): void {
    if (event.code === "protocol" && !event.sessionId && !event.clientId) return;
    this.#deltas.flush();
    if (event.code === "run_failed" && event.clientId && this.#localStart) {
      this.failed(event.message, event.code, event.clientId);
      return;
    }
    if (event.sessionId && !this.#localStart && event.code !== "run_failed") {
      this.live = false;
      this.liveLabel = "Error";
      this.thread.pendingCalls = [];
    }
    this.thread.push(notices.eventErrorItem(event));
  }
  apply(event: SessionEvent): void {
    if (event.type === "task.progress") {
      this.progress.apply(event.progress, this.thread.restoring);
      return;
    }
    this.#usage = tokenUsageEvent(this.#usage, event);
    if (event.type === "twin.activity") {
      this.twin.apply(event.activity);
      return;
    }
    if (event.type !== "provider.retry") clearRetry(this.retry);
    const restoring = this.thread.restoring;
    if (!restoring) {
      if (event.type === "worker.event") {
        this.#workerEvent(event, false);
        return;
      }
      if (
        tryBatchMainDelta(this.#deltas, event as never, (label) => {
          this.live = true;
          this.liveLabel = label;
        })
      )
        return;
      this.#deltas.flush();
    }
    switch (event.type) {
      case "worker.acceptance":
        this.worker.acceptance(event.acceptance);
        return;
      case "hook.finished":
        this.hookRuns = [...this.hookRuns.slice(-49), event.hook];
        return;
      case "subagent.started":
      case "subagent.event":
      case "subagent.finished":
        viewEvents.applySubagentEvent(
          {
            subagents: this.subagents,
            thread: this.thread,
            syncSubagents: (ids) => this.#syncSubagents(ids),
            startCall: (call) => void this.thread.startTool(call, "main", event.timestamp),
          },
          event,
          event,
        );
        return;
      case "worker.event":
        this.#workerEvent(event, restoring);
        return;
      case "tool.output":
        this.thread.toolOutput(event.callId, event.text, event.image);
        return;
      case "session.state":
        this.applyState(event.state);
        return;
      case "session.started":
        this.#started(event);
        return;
      case "steer.applied":
        viewEvents.applySteerApplied(this.thread, (id) => this.#deliverQueue(id), event);
        return;
      case "notice.applied":
        viewEvents.applyNotice(this.thread, event, "main", this.isTalker);
        return;
      case "turn.started":
        this.thread.turnStarted(event.turn, event.timestamp);
        this.liveLabel = "Thinking";
        return;
      case "reasoning.delta":
        this.thread.reasoningDelta(event.text, event.timestamp);
        this.live = true;
        this.liveLabel = "Thinking";
        return;
      case "tool_call.progress":
        if (this.thread.progressToolCall(event.index, event.name, event.delta, event.timestamp)) {
          this.live = true;
          this.liveLabel = "Preparing a call";
        }
        return;
      case "message.started":
      case "message.delta":
        this.thread.appendText(event.type === "message.delta" ? event.text : "", event.timestamp);
        this.live = true;
        this.liveLabel = "Writing";
        return;
      case "message.finished":
        this.thread.finishMessage(
          event.display?.text ?? event.text,
          event.display?.reasoning ?? event.reasoning,
          event.toolCalls,
          event.display?.summary ?? event.summary,
          event.timestamp,
          event.reasoningStartedAt,
        );
        if (event.toolCalls.some((call) => !isInternalCoordinationTool(call.name)))
          this.liveLabel = "Working";
        return;
      case "message.reset":
        this.thread.messageReset("main", event.reason);
        this.live = true;
        return;
      case "translation.failed":
        this.thread.note(
          "refresh",
          t("Untranslated response"),
          t("Translation unavailable"),
          event.message,
        );
        if (!restoring) toast.show(event.message);
        return;
      case "input.translated":
        return;
      case "model.fallback": {
        const notice = notices.fallbackNotice(event);
        this.thread.note("refresh", notice.label, notice.meta, notice.details);
        if (!restoring) toast.show(notice.toast);
        return;
      }
      case "provider.retry":
        if (restoring) return;
        setRetry(this.retry, event.until, event.kind);
        this.live = true;
        this.#retryKind = event.kind;
        return;
      case "tool.started":
        this.live = true;
        if (isInternalCoordinationTool(event.call.name)) {
          this.liveLabel = "Thinking";
          return;
        }
        this.liveLabel = "Working";
        this.thread.startTool(event.call, "main", event.timestamp);
        this.#syncSubagentCall(event.call.id);
        return;
      case "tool.explained":
        this.thread.explainTool(event.callId, event.explanation);
        return;
      case "session.titled":
        this.title = event.title;
        return;
      case "tool.finished": {
        if (isInternalCoordinationTool(event.call.name)) return;
        const done = this.thread.finishTool(event.call, event.result, "main", event.timestamp);
        this.#syncSubagentCall(event.call.id);
        if (done.checkpoint && !restoring) this.#hooks.checkpointSaved();
        return;
      }
      case "context.usage":
        this.thread.compactions.compactable = true;
        applyContextUsage(this.context, event, restoring || this.isTalker);
        return;
      case "context.compaction":
        this.thread.compactions.apply(this.thread.items, event, undefined, event.timestamp);
        return;
      case "context.compacted":
        this.context.compacted();
        this.thread.compactions.apply(this.thread.items, event, undefined, event.timestamp);
        return;
      case "turn.finished":
        this.liveLabel = "Thinking";
        return;
      case "approval.requested":
        this.thread.push(notices.approvalRequestedItem(event.sessionId, event.approval));
        this.liveLabel = "Awaiting approval";
        return;
      case "approval.resolved":
        this.thread.resolveApproval(event.id, event.choice, event.by);
        if (this.busy) this.liveLabel = "Working";
        return;
      case "question.requested":
      case "question.resolved": {
        const action = this.questions.applyEvent(event);
        if (action === "requested") this.liveLabel = "Waiting for your answer";
        else if (this.busy) this.liveLabel = "Working";
        return;
      }
      case "job.started":
        this.upsertJob(event.job);
        return;
      case "job.finished":
        this.upsertJob(event.job);
        this.thread.push(notices.jobNotice(event.job));
        if (event.checkpoint !== undefined && !restoring) this.#hooks.checkpointSaved();
        return;
      case "task.budget":
        this.taskBudget = event.budget;
        return;
      case "budget":
        this.budget = event.budget;
        return;
      case "run.interrupted":
        this.thread.finishRun(
          notices.interruptedResult(event.sessionId),
          event.timestamp ?? event.at,
        );
        this.thread.push(notices.interruptedNotice(event.reason, event.at));
        this.#interruptSubagents();
        this.live = false;
        this.liveLabel = "Interrupted";
        return;
      case "session.finished":
        viewEvents.applySessionFinished(this, event.result, event.timestamp, () =>
          this.#syncSubagents(),
        );
        return;
    }
  }
  #workerEvent(event: Extract<SessionEvent, { type: "worker.event" }>, restoring: boolean): void {
    viewEvents.applyWorkerEvent(
      {
        deltas: this.#deltas,
        thread: this.thread,
        worker: this.worker,
        workerContext: this.workerContext,
        subagents: this.subagents,
        syncSubagents: (ids) => this.#syncSubagents(ids),
        syncSubagentCall: (callId) => this.#syncSubagentCall(callId),
        interruptSubagents: () => this.#interruptSubagents(),
        abortLocalContinuation: () => {
          if (!this.#localStart || this.#localStart.messageId) return;
          this.#localStart = null;
          this.pendingSend = false;
          this.thread.abortContinuation();
          this.thread.settleNotices();
          this.live = this.state?.running ?? false;
        },
        checkpointSaved: () => this.#hooks.checkpointSaved(),
      },
      event,
      restoring,
    );
  }
  #started(event: Extract<SessionEvent, { type: "session.started" }>): void {
    const consumeLocalStart = (hasQueueId: boolean) => {
      const current = this.#localStart;
      this.#localStart = null;
      return {
        local: Boolean(current) && !hasQueueId && !this.thread.restoring,
        messageId: current?.messageId,
      };
    };
    viewEvents.applySessionStarted(this, event, {
      deliverQueue: (id) => this.#deliverQueue(id),
      consumeLocalStart,
    });
  }
  #deliverQueue(id: string): void {
    this.#deliveredQueueIds.add(id);
    if (this.dispatched.length > 0)
      this.dispatched = this.dispatched.filter((item) => item.queueId !== id);
  }
  #interruptSubagents(): void {
    const ids = this.subagents.interruptRunning();
    if (ids.length > 0) this.#syncSubagents(ids);
  }
  #syncSubagentCall(callId: string): void {
    const ids = this.subagents.idsByCallId(callId);
    if (ids.length > 0) this.#syncSubagents(ids);
  }
  #syncSubagents(ids?: Iterable<string>): void {
    if (this.thread.restoring) return;
    this.subagents.syncActions(this.thread, ids);
  }
}
