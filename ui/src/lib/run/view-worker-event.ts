import { FRESH_LOOK_AGENT } from "../../../../shared/fresh-look";
import type { InlineImage } from "../../../../shared/inline-images";
import type { SessionState } from "../../../../shared/session-state";
import type { ContextMeter } from "../context-meter.svelte";
import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";
import {
  messageDisplayText,
  messageImagesFromAttachments,
  messageImagesFromInline,
  patchMessageImages,
  promptTitle,
} from "../message-images";
import { isOwnWords } from "../message-types";
import { nowIso } from "../run-helpers";
import type { AgentBudget, AgentEvent, AgentInfo, AgentRunResult, AgentToolCall } from "../types";
import { applyContextUsage } from "./context-view";
import { type DeltaBatcher, tryBatchSubagentDelta, tryBatchWorkerDelta } from "./delta-batcher";
import * as notices from "./notices";
import type { SubagentsView } from "./subagents.svelte";
import type { ThreadView } from "./thread.svelte";
import { hasCheckpoint as hasWorkerCheckpoint } from "./thread-artifacts";
import type { TwinView } from "./twin-view.svelte";
import type { WorkerView } from "./worker.svelte";

type SubagentEvent = Extract<
  AgentEvent,
  { type: "subagent.started" | "subagent.event" | "subagent.finished" }
>;
type WorkerEnvelope = Extract<AgentEvent, { type: "worker.event" }>;

export interface WorkerEventHost {
  deltas: DeltaBatcher;
  thread: ThreadView;
  worker: WorkerView;
  workerContext: ContextMeter;
  subagents: SubagentsView;
  syncSubagents(ids?: Iterable<string>): void;
  syncSubagentCall(callId: string): void;
  interruptSubagents(): void;
  abortLocalContinuation(): void;
  checkpointSaved(): void;
}

/** A subagent the harness or a script started has no tool event that announces its card. */
function unannouncedCall(thread: ThreadView, event: SubagentEvent): AgentToolCall | undefined {
  if (event.type !== "subagent.started") return;
  const { callId, agent, prompt } = event.subagent;
  const announced = thread.items.some((row) =>
    (row.kind === "run" ? row.summary.list : row.kind === "worker" ? row.actions : []).some(
      (action) => action.id === callId,
    ),
  );
  return announced ? undefined : { id: callId, name: "task", args: { agent, prompt } };
}

export function applySubagentEvent(
  host: Pick<WorkerEventHost, "subagents" | "syncSubagents"> & {
    thread: ThreadView;
    startCall(call: AgentToolCall): void;
  },
  event: SubagentEvent,
  timing: Pick<AgentEvent, "timestamp" | "reasoningStartedAt">,
): void {
  host.subagents.apply(event, timing);
  const call = unannouncedCall(host.thread, event);
  if (call) host.startCall(call);
  if (event.type === "subagent.started") host.syncSubagents([event.subagent.id]);
  else if (event.type === "subagent.finished" || event.event.type === "subagent.update")
    host.syncSubagents([event.id]);
  if (event.type !== "subagent.finished" || event.cancelled) return;
  if (host.subagents.byId(event.id)?.agent !== FRESH_LOOK_AGENT) return;
  const notice = notices.freshLookNotice(event.result);
  if (notice) host.thread.push(notice);
}

export function applyNotice(
  thread: ThreadView,
  event: Extract<AgentEvent, { type: "notice.applied" }>,
  source: "main" | "worker",
  coordinator = false,
): void {
  if (event.skillReferences?.length) {
    const names = event.skillReferences.map(({ name }) => name).join(", ");
    thread.note("spark", t("Skills added to the context"), names, event.text, source);
  } else if (source === "main" && !coordinator && !event.internal) {
    thread.note("terminal", t("The model received the background command result"), "", event.text);
  }
}

export function applyWorkerEvent(
  host: WorkerEventHost,
  event: WorkerEnvelope,
  restoring: boolean,
): void {
  const inner = event.event;
  if (
    inner.type === "subagent.started" ||
    inner.type === "subagent.event" ||
    inner.type === "subagent.finished"
  ) {
    if (
      !restoring &&
      inner.type === "subagent.event" &&
      tryBatchSubagentDelta(host.deltas, inner, event.timestamp)
    ) {
      return;
    }
    if (!restoring) host.deltas.flush();
    const { subagents, syncSubagents } = host;
    const { thread } = host.worker;
    const startCall = (call: AgentToolCall) =>
      host.worker.apply({
        ...event,
        event: { type: "tool.started", sessionId: inner.sessionId, call },
      });
    applySubagentEvent({ subagents, syncSubagents, thread, startCall }, inner, event);
    return;
  }
  if (
    !restoring &&
    tryBatchWorkerDelta(host.deltas, inner as never, event.timestamp, host.worker.running, () =>
      host.worker.markThinking(),
    )
  ) {
    return;
  }
  if (!restoring) host.deltas.flush();
  if (inner.type === "session.started" && !restoring) {
    host.abortLocalContinuation();
  }
  host.worker.apply(event);
  if (inner.type === "tool.started" || inner.type === "tool.finished") {
    host.syncSubagentCall(inner.call.id);
  } else if (inner.type === "run.interrupted") {
    host.thread.compactions.settle("worker");
    host.interruptSubagents();
  } else if (inner.type === "session.finished") {
    host.thread.compactions.settle("worker");
    host.syncSubagents();
  }
  if (inner.type === "notice.applied") applyNotice(host.thread, inner, "worker");
  else if (inner.type === "context.usage") applyContextUsage(host.workerContext, inner, restoring);
  else if (inner.type === "context.compaction" || inner.type === "context.compacted") {
    if (inner.type === "context.compacted") host.workerContext.compacted();
    host.thread.compactions.apply(host.thread.items, inner, "worker", event.timestamp);
  } else if (inner.type === "tool.finished" && hasWorkerCheckpoint(inner.result) && !restoring) {
    host.checkpointSaved();
  }
}

export interface AttachHost {
  budget: AgentBudget | null;
  taskBudget: AgentBudget | null;
  context: ContextMeter;
  worker: WorkerView;
  twin: TwinView;
  applyState(state: SessionState): void;
}

export function attachViewInfo(host: AttachHost, info: AgentInfo | undefined): void {
  if (info?.budget) host.budget = info.budget;
  if (info?.taskBudget) host.taskBudget = info.taskBudget;
  if (info?.context) host.context.apply(info.context);
  if (info?.sessionState) host.applyState(info.sessionState);
  const worker = (info as { worker?: { state?: SessionState; acceptance?: never } })?.worker;
  if (worker?.acceptance) host.worker.acceptance(worker.acceptance);
  if (worker?.state) host.worker.attachState(worker.state, info?.sessionId);
  const twin = (info as { twin?: { running?: boolean } })?.twin;
  if (twin?.running === false) host.twin.settleIdle();
}

export interface StartHost {
  isTalker: boolean;
  thread: ThreadView;
  worker: WorkerView;
  lastPrompt: string;
  title: string;
  budget: AgentBudget | null;
  pendingSend: boolean;
  live: boolean;
  get liveLabel(): string;
  set liveLabel(label: MessageKey);
}

export function beginTaskPrompt(
  host: { progress: { dismiss(): void }; thread: ThreadView; lastPrompt: string; title: string },
  prompt: string,
  inlineImages?: readonly InlineImage[],
): string | undefined {
  host.progress.dismiss();
  const images = messageImagesFromInline(prompt, inlineImages);
  host.thread.beginRun(prompt, nowIso(), Date.now(), undefined, false, images);
  host.lastPrompt = prompt;
  host.title ||= promptTitle(prompt, images);
  return host.thread.items.at(-1)?.id;
}

export function applySessionStarted(
  host: StartHost,
  event: Extract<AgentEvent, { type: "session.started" }>,
  hooks: {
    deliverQueue(id: string): void;
    consumeLocalStart(hasQueueId: boolean): { local: boolean; messageId?: string | undefined };
  },
): void {
  host.isTalker = event.role === "talker";
  if (event.queueId) hooks.deliverQueue(event.queueId);
  const prompt = event.prompt ?? "";
  const images = messageImagesFromAttachments(event.attachments ?? event.attachmentSnapshot?.media);
  const started = hooks.consumeLocalStart(Boolean(event.queueId));
  if (!event.internal) host.worker.settleContinuation();
  host.thread.settleNotices();
  if (started.local) {
    host.thread.startClock(event.timestamp);
    if (started.messageId) patchMessageImages(host.thread.items, started.messageId, images);
    const sent = host.thread.items.find((item) => item.id === started.messageId);
    if (sent?.kind === "message" && event.messageId) sent.messageId = event.messageId;
  } else if (event.continuation) host.thread.continueRun(event.timestamp);
  else if (event.resumed || event.internal) {
    host.thread.beginRun(null, undefined, event.timestamp, undefined, host.worker.running);
    if (event.resumed) host.thread.push(notices.resumedNotice());
  } else {
    const at = new Date(event.timestamp ?? Date.now()).toISOString();
    host.thread.beginRun(prompt, at, event.timestamp, event.actor, host.worker.running, images);
    const sent = host.thread.items.at(-1);
    if (sent?.kind === "message") {
      if (event.messageId) sent.messageId = event.messageId;
      if (event.orchestrator) sent.orchestrator = event.orchestrator;
    }
    host.lastPrompt = prompt;
    if (isOwnWords(event.actor)) {
      const label = messageDisplayText(prompt, images);
      host.title ||= label.split("\n")[0]?.slice(0, 72) ?? "";
    }
  }
  if (event.budget) host.budget = event.budget;
  host.pendingSend = false;
  host.live = true;
  host.liveLabel = "Thinking";
}

export interface FinishHost {
  isTalker: boolean;
  thread: ThreadView;
  worker: WorkerView;
  budget: AgentBudget | null;
  live: boolean;
  get liveLabel(): string;
  set liveLabel(label: MessageKey);
}

export function applySteerApplied(
  thread: ThreadView,
  deliverQueue: (id: string) => void,
  event: Extract<AgentEvent, { type: "steer.applied" }>,
): void {
  if (event.queueId) deliverQueue(event.queueId);
  const images = messageImagesFromAttachments(event.attachments ?? event.attachmentSnapshot?.media);
  const message = notices.steerMessageItem(event.text, event.actor, images);
  if (event.timestamp) message.at = new Date(event.timestamp).toISOString();
  if (event.messageId) message.messageId = event.messageId;
  if (event.orchestrator) message.orchestrator = event.orchestrator;
  thread.push(message);
}

export function applySessionFinished(
  host: FinishHost,
  result: AgentRunResult,
  timestamp: number | undefined,
  syncSubagents: () => void,
): void {
  if (host.isTalker && host.worker.running) host.thread.finishTalkerTurn(timestamp);
  else host.thread.finishRun(result, timestamp);
  syncSubagents();
  if (result.budget) host.budget = result.budget;
  if (result.stopReason === "budget") host.thread.push(notices.budgetNotice(result));
  host.live = false;
  host.liveLabel = "Done";
}

export interface ResetHost {
  progress: { reset(): void };
  generation: number;
  thread: ThreadView;
  questions: { reset(): void };
  hookRuns: unknown[];
  worker: WorkerView;
  twin: TwinView;
  subagents: SubagentsView;
  state: SessionState | null;
  pendingSend: boolean;
  isTalker: boolean;
  live: boolean;
  get liveLabel(): string;
  set liveLabel(label: MessageKey);
  title: string;
  queued: unknown[];
  dispatched: unknown[];
  budget: AgentBudget | null;
  taskBudget: AgentBudget | null;
  context: ContextMeter;
  workerContext: ContextMeter;
  lastPrompt: string;
}

export function resetTaskView(host: ResetHost, title: string): void {
  host.generation += 1;
  host.thread.clear();
  host.questions.reset();
  host.progress.reset();
  host.hookRuns = [];
  host.worker.reset();
  host.twin.reset();
  host.subagents.reset();
  host.state = null;
  host.pendingSend = host.isTalker = host.live = false;
  host.liveLabel = "Working";
  host.title = title;
  host.queued = [];
  host.dispatched = [];
  host.budget = host.taskBudget = null;
  host.context.reset();
  host.workerContext.reset();
  host.lastPrompt = "";
}
