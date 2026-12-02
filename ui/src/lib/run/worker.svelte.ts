import {
  newerSessionState,
  type SessionState,
  SessionStateSchema,
} from "../../../../shared/session-state";
import type { WorkerAcceptance } from "../../../../shared/worker-assignment";
import type { AgentEvent } from "../agent-protocol";
import { compactionMeta } from "../context-meter.svelte";
import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";
import { fallbackReason, retryLabel } from "../run-errors";
import { nextId, nowIso } from "../run-helpers";
import type { AgentJob, ApprovalItem, PendingToolCall, RunAction, WorkerItem } from "../types";
import { isInternalCoordinationTool } from "./internal-tools";
import { interruptedNotice, jobNotice } from "./notices";
import type { QuestionsView } from "./questions.svelte";
import type { ThreadView } from "./thread.svelte";
import { emptyTokenUsage, tokenUsageEvent } from "./token-usage";

/**
 * Projects Worker lifecycle events directly into the unified conversation thread so the user
 * experiences one cohesive agent rather than a split transcript.
 */
export class WorkerView {
  #current = $state<WorkerItem | undefined>();
  #acceptance = $state<WorkerAcceptance | undefined>();
  #continuationSettled = $state(false);
  #liveLabel = $state<MessageKey>("Thinking");
  #retryKind = $state<string | null>(null);
  #state: SessionState | null = null;
  #retiredEpochs = new Set<string>();
  #ignoredCallIndices = new Set<number>();
  retryUntil = $state(0);
  usage = $state(emptyTokenUsage());
  jobs = $state<AgentJob[]>([]);
  pendingCalls = $state<PendingToolCall[]>([]);
  stopping = $state(false);

  constructor(
    private readonly thread: ThreadView,
    private readonly questions?: QuestionsView,
  ) {}

  get liveLabel(): string {
    if (this.stopping) return t("Waiting for the step to finish");
    if (this.#acceptance?.phase === "reviewing") return t("Reviewing result");
    if (
      this.#acceptance?.phase === "unconfirmed" ||
      (this.#current?.status === "done" &&
        this.#current.acceptance &&
        this.#current.acceptance.phase !== "accepted")
    )
      return t("Completion unconfirmed");
    return this.#retryKind ? retryLabel(this.#retryKind) : t(this.#liveLabel);
  }

  get items(): WorkerItem[] {
    return this.thread.items.filter((item): item is WorkerItem => item.kind === "worker");
  }

  get running(): boolean {
    return (
      this.#current?.status === "running" ||
      this.#acceptance?.phase === "running" ||
      this.#acceptance?.phase === "reviewing"
    );
  }

  get resumable(): boolean {
    return (
      !this.#continuationSettled &&
      (this.#current?.status === "stopped" ||
        this.#current?.status === "interrupted" ||
        this.#current?.status === "error" ||
        this.#acceptance?.phase === "unconfirmed")
    );
  }

  settleContinuation(): void {
    this.#continuationSettled = !this.running;
  }

  markThinking(): void {
    this.#status("Thinking");
  }

  reset(): void {
    this.#current = undefined;
    this.#acceptance = undefined;
    this.#continuationSettled = false;
    this.#state = null;
    this.#retiredEpochs.clear();
    this.#ignoredCallIndices.clear();
    this.stopping = false;
    this.usage = emptyTokenUsage();
    this.jobs = [];
    this.pendingCalls = [];
    this.#status("Thinking");
  }

  attachState(input: SessionState | undefined, sessionId?: string): void {
    if (!input) return;
    const state = SessionStateSchema.parse(input);
    const parentId =
      sessionId ??
      (state.sessionId.endsWith("_worker") ? state.sessionId.slice(0, -7) : state.sessionId);
    this.apply({
      type: "worker.event",
      sessionId: parentId,
      event: { type: "session.state", sessionId: state.sessionId, state },
    });
  }

  disconnected(): void {
    if (this.#acceptance?.phase === "running" || this.#acceptance?.phase === "reviewing") {
      this.acceptance({ ...this.#acceptance, phase: "unconfirmed" });
    }
    this.pendingCalls = [];
    if (this.#current?.status === "running") {
      this.thread.finishWorkerRun("stopped");
      this.#finish(this.#current, "interrupted");
    }
  }

  acceptance(state: WorkerAcceptance): void {
    this.#acceptance = state;
    for (const item of this.items) {
      if (item.acceptance?.taskId === state.taskId) item.acceptance = state;
    }
  }

  apply(envelope: Extract<AgentEvent, { type: "worker.event" }>): void {
    const event = envelope.event;
    this.usage = tokenUsageEvent(this.usage, event);
    // Stopping a conversation also publishes an idle snapshot for a Worker that never ran.
    if (!this.#current && event.type === "session.state" && !event.state.running) return;
    if (event.type === "session.started" || !this.#current) {
      if (event.type === "session.started") {
        this.#state = null;
        this.#retiredEpochs.clear();
        this.#ignoredCallIndices.clear();
        this.pendingCalls = [];
      }
      this.stopping = false;
      this.#continuationSettled = false;
      this.#status("Thinking");
      if (event.type === "session.started" && event.continuation && this.#current) {
        this.thread.continueRun(envelope.timestamp, false, "worker");
        this.#current.status = "running";
        if (this.#acceptance) this.#current.acceptance = this.#acceptance;
      } else {
        const item: WorkerItem = {
          kind: "worker",
          id: nextId("worker"),
          sessionId: envelope.sessionId,
          status: "running",
          actions: [],
          ...(this.#acceptance ? { acceptance: this.#acceptance } : {}),
        };
        this.thread.push(item);
        // Read the reactive object owned by ThreadView, not the pre-proxy local value.
        this.#current = this.thread.items.find(
          (entry): entry is WorkerItem => entry.kind === "worker" && entry.id === item.id,
        );
      }
    }
    const item = this.#current;
    if (!item) return;
    switch (event.type) {
      case "session.started":
        return;
      case "session.state": {
        const state = SessionStateSchema.parse(event.state);
        if (!newerSessionState(this.#state, state, this.#retiredEpochs)) return;
        if (this.#state && this.#state.epoch !== state.epoch)
          this.#retiredEpochs.add(this.#state.epoch);
        this.#state = state;
        this.stopping = state.running && (state.stopRequested ?? false);
        this.jobs = state.jobs;
        if (state.approvals.length > 0) this.#status("Awaiting approval");
        else if ((state.questions?.length ?? 0) > 0) this.#status("Waiting for your answer");
        else if (
          this.#liveLabel === "Awaiting approval" ||
          this.#liveLabel === "Waiting for your answer"
        )
          this.#status("Working");
        this.questions?.syncState(state, envelope.sessionId, "worker");
        const pending = new Set(state.approvals.map((approval) => approval.id));
        for (const approval of state.approvals) {
          if (
            !this.thread.items.some(
              (entry) => entry.kind === "approval" && entry.approval.id === approval.id,
            )
          ) {
            this.#approval(envelope.sessionId, approval);
          }
        }
        for (const entry of this.thread.items) {
          if (
            entry.kind === "approval" &&
            entry.owner === "worker" &&
            entry.state === "pending" &&
            !pending.has(entry.approval.id)
          ) {
            entry.state = "deny";
            entry.by = "aborted";
          }
        }
        for (const resolution of state.approvalResolutions ?? []) {
          this.thread.resolveApproval(resolution.id, resolution.choice, resolution.by);
        }
        if (!state.running && item.status === "running") {
          const status = state.interrupted
            ? "interrupted"
            : state.phase === "failed"
              ? "error"
              : state.phase === "stopped"
                ? "stopped"
                : "done";
          this.thread.finishWorkerRun(
            status === "done" ? "end" : status === "error" ? "error" : "stopped",
            envelope.timestamp,
          );
          this.#finish(item, status);
        }
        return;
      }
      case "turn.started":
        this.#ignoredCallIndices.clear();
        this.pendingCalls = [];
        this.thread.turnStarted(event.turn, envelope.timestamp, "worker");
        this.#status("Thinking");
        return;
      case "reasoning.delta":
        this.thread.reasoningDelta(event.text, envelope.timestamp, "worker");
        this.#status("Thinking");
        return;
      case "message.started":
      case "message.delta":
        this.thread.stopReasoning(envelope.timestamp, "worker");
        // Worker drafts internal summaries in English; keep status unified until Talker streams.
        this.#status("Working");
        return;
      case "message.reset":
        this.thread.messageReset("worker", event.reason);
        this.#status("Thinking");
        return;
      case "message.finished": {
        const reasoning = event.display?.reasoning ?? event.reasoning;
        this.thread.finishMessage(
          "",
          reasoning,
          event.toolCalls,
          undefined,
          envelope.timestamp,
          envelope.reasoningStartedAt,
          "worker",
        );
        this.#ignoredCallIndices.clear();
        this.pendingCalls = [];
        this.#status("Working");
        return;
      }
      case "tool_call.progress":
        if (this.#progressCall(event.index, event.name, event.delta, envelope.timestamp)) {
          this.#status("Preparing a call");
        }
        return;
      case "job.started":
      case "job.finished":
        this.jobs = [event.job, ...this.jobs.filter((job) => job.id !== event.job.id)];
        if (event.type === "job.finished") this.thread.push(jobNotice(event.job));
        return;
      case "tool.started":
        this.pendingCalls = [];
        if (isInternalCoordinationTool(event.call.name)) return;
        this.#set(item, this.thread.startTool(event.call, "worker", envelope.timestamp));
        this.#status("Working");
        return;
      case "tool.explained":
        this.thread.explainTool(event.callId, event.explanation);
        for (const action of item.actions) {
          if (action.id === event.callId) action.explanation = event.explanation;
        }
        return;
      case "tool.output":
        this.thread.toolOutput(event.callId, event.text);
        return;
      case "tool.finished":
        if (isInternalCoordinationTool(event.call.name)) return;
        this.#set(
          item,
          this.thread.finishTool(event.call, event.result, "worker", envelope.timestamp).action,
        );
        this.#status("Working");
        return;
      case "approval.requested":
        this.#approval(envelope.sessionId, event.approval);
        this.#status("Awaiting approval");
        return;
      case "approval.resolved":
        this.thread.resolveApproval(event.id, event.choice, event.by);
        this.#status("Working");
        return;
      case "question.requested":
        this.questions?.request(envelope.sessionId, event.question, "worker");
        this.#status("Waiting for your answer");
        return;
      case "question.resolved":
        this.questions?.resolve(event.resolution.id);
        this.#status("Working");
        return;
      case "provider.retry":
        if (!this.thread.restoring) {
          this.#retryKind = event.kind;
          this.retryUntil = event.until;
        }
        return;
      case "turn.finished":
        this.#status("Thinking");
        return;
      case "context.compacted":
        if (event.page === undefined) {
          this.thread.note(
            "layers",
            t("Context compacted"),
            compactionMeta(event),
            event.displaySummary ?? event.summary,
            "worker",
          );
        }
        return;
      case "model.fallback":
        this.thread.note(
          "refresh",
          t("Fallback model {0} responded", [event.model]),
          event.provider,
          fallbackReason(event.reason),
          "worker",
        );
        this.#status("Thinking");
        return;
      case "translation.failed":
        this.thread.note(
          "refresh",
          t("Untranslated response"),
          t("Translation unavailable"),
          event.message,
          "worker",
        );
        return;
      case "run.interrupted":
        this.thread.finishWorkerRun("stopped", envelope.timestamp ?? event.at);
        this.thread.push(interruptedNotice(event.reason, event.at));
        this.#finish(item, "interrupted");
        return;
      case "session.finished":
        this.thread.finishWorkerRun(event.result.stopReason, envelope.timestamp);
        this.#finish(
          item,
          event.result.stopReason === "done" || event.result.stopReason === "end"
            ? "done"
            : event.result.stopReason === "stopped"
              ? "stopped"
              : "error",
        );
        return;
      case "error":
        this.thread.finishWorkerRun("error", envelope.timestamp);
        this.thread.push({
          kind: "error",
          id: nextId("err"),
          text: event.message,
          code: event.code,
          at: nowIso(),
          ...(event.limit ? { limit: event.limit } : {}),
          ...(event.resetAt !== undefined ? { resetAt: event.resetAt } : {}),
        });
        this.#status("Error");
        return;
    }
  }

  #progressCall(index: number, name?: string, delta?: string, timestamp?: number): boolean {
    if (isInternalCoordinationTool(name)) {
      this.#ignoredCallIndices.add(index);
      return false;
    }
    if (this.#ignoredCallIndices.has(index)) return false;
    this.thread.stopReasoning(timestamp, "worker");
    const existing = this.pendingCalls.find((call) => call.index === index);
    this.pendingCalls = existing
      ? this.pendingCalls.map((call) =>
          call.index === index
            ? { ...call, name: name ?? call.name, args: call.args + (delta ?? "") }
            : call,
        )
      : [{ index, name: name ?? "", args: delta ?? "" }];
    return true;
  }

  #set(item: WorkerItem, action: RunAction): void {
    const index = item.actions.findIndex((entry) => entry.id === action.id);
    if (index >= 0) item.actions[index] = action;
    else item.actions.push(action);
  }

  #approval(sessionId: string, pending: ApprovalItem["approval"]): void {
    const approval = $state<ApprovalItem>({
      kind: "approval",
      id: nextId("apr"),
      sessionId,
      approval: pending,
      state: "pending",
      owner: "worker",
    });
    this.thread.push(approval);
  }

  #finish(item: WorkerItem, status: WorkerItem["status"]): void {
    this.stopping = false;
    this.pendingCalls = [];
    this.#ignoredCallIndices.clear();
    const label: Record<WorkerItem["status"], MessageKey> = {
      running: "Working",
      done: "Done",
      stopped: "Stopped",
      error: "Error",
      interrupted: "Interrupted",
    };
    this.#status(label[status]);
    item.status = status;
    if (
      status !== "running" &&
      status !== "done" &&
      this.#acceptance &&
      (this.#acceptance.phase === "running" || this.#acceptance.phase === "reviewing") &&
      (!item.acceptance || item.acceptance.taskId === this.#acceptance.taskId)
    ) {
      this.acceptance({
        ...this.#acceptance,
        phase: status === "stopped" ? "stopped" : status === "error" ? "error" : "unconfirmed",
      });
    }
    for (const action of item.actions) {
      if (!action.running && action.state !== "interrupted") continue;
      action.running = false;
      action.state = "interrupted";
      action.failed = true;
      action.detail = {
        ...action.detail,
        error: t("Call interrupted; completion was not confirmed"),
      };
    }
    this.questions?.clearOwner("worker");
    for (const entry of this.thread.items) {
      if (entry.kind === "approval" && entry.owner === "worker" && entry.state === "pending") {
        entry.state = "deny";
        entry.by = "aborted";
      }
    }
  }

  #status(label: MessageKey): void {
    this.#retryKind = null;
    this.retryUntil = 0;
    this.#liveLabel = label;
  }
}
