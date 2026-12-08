import workerNotice from "../../prompts/worker-notice.md" with { type: "text" };
import { wrapUntrusted } from "../core/loop/tool-message";
import type { SerializedQueue } from "../core/queue/types";
import type { RunBudget } from "../core/session/budget";
import type { SessionHandle, SessionOptions } from "../core/session/session";
import type { Event, ReasoningEffort, RunResult, SessionEvent } from "../core/types";
import { replayMessages } from "../store/events/replay";
import type { ConversationAcceptance } from "./conversation-acceptance";
import { workerHaltFallback } from "./conversation-helpers";
import type { SessionTwinDriver } from "./session-twin";
import {
  appendAttachmentsNote,
  type ResolvedWorkerAttachments,
  type WorkerAttachmentRelay,
} from "./worker-attachments";
import type { WorkerAttachment } from "./worker-tool";

const WORKER_FAILURE_TURN_REASONS = new Set([
  "page_blocked",
  "goal_blocked",
  "goal_no_progress",
  "repetition_loop",
  "completion_deferred",
]);

export interface WorkerExecutionContext {
  readonly worker: SessionHandle;
  readonly workerId: string;
  readonly acceptance: ConversationAcceptance;
  readonly twinDriver?: SessionTwinDriver;
  readonly isActive: () => boolean;
  readonly resetTurnReason: () => void;
  readonly lastTurnReason: () => string | undefined;
  readonly publish: (result: RunResult) => void;
  readonly report: (error: unknown) => void;
}

/** Runs Worker, verifies acceptance criteria without false passes, and gates completion on Twin review. */
export async function runWorkerExecution(
  ctx: WorkerExecutionContext,
  input: {
    task: string;
    reasoning?: ReasoningEffort;
    resume?: "resumed" | "continuation";
    attached?: ResolvedWorkerAttachments;
  },
): Promise<void> {
  try {
    let prompt = input.task;
    let actor: "twin" | undefined;
    let resume = input.resume;
    let attached = input.attached;
    while (ctx.isActive()) {
      ctx.resetTurnReason();
      const result = (await ctx.worker.send({
        type: "run",
        sessionId: ctx.workerId,
        prompt,
        ...(input.reasoning ? { reasoning: input.reasoning } : {}),
        ...(resume ? { [resume]: true } : {}),
        ...(actor ? { actor } : {}),
        ...(attached?.attachments ? { attachments: attached.attachments } : {}),
        ...(attached?.attachmentSnapshot
          ? { attachmentSnapshot: attached.attachmentSnapshot }
          : {}),
      })) as RunResult;
      if (!ctx.isActive()) return;
      const reason = ctx.lastTurnReason();
      const failedEnd =
        result.stopReason === "end" &&
        reason !== undefined &&
        WORKER_FAILURE_TURN_REASONS.has(reason);
      ctx.acceptance.reviewing(result, { failed: failedEnd });
      if (
        (result.stopReason !== "done" && result.stopReason !== "end") ||
        failedEnd ||
        ctx.acceptance.hasOpenCriteria()
      ) {
        ctx.publish({ ...result, pass: false });
        return;
      }
      if (ctx.twinDriver) {
        const review = await ctx.twinDriver.reviewWorkerFinal(result);
        if (!ctx.isActive()) return;
        if (review.outcome === "revise") {
          ctx.acceptance.reopen(review.text);
          prompt = review.text;
          actor = "twin";
          resume = undefined;
          attached = undefined;
          continue;
        }
        if (
          review.outcome === "ask_user" ||
          review.outcome === "error" ||
          review.outcome === "cancelled"
        ) {
          ctx.publish({ ...result, pass: false });
          return;
        }
      }
      ctx.publish({ ...result, pass: true });
      return;
    }
  } catch (error) {
    if (ctx.isActive()) {
      ctx.acceptance.phase("error");
      ctx.report(error);
    }
  }
}

export function formatWorkerResultNotice(
  result: RunResult,
  acceptance: ConversationAcceptance,
  partial: string | undefined,
  workerId: string,
): string {
  const body = [partial, result.summary.slice(0, 8_000)].filter(Boolean).join("\n\n");
  return `Worker status: ${result.stopReason}\n\n${acceptance.markdown()}\n\n${wrapUntrusted(body, { source: "mcp", ref: workerId })}`;
}

export function recordWorkerHaltFallback(
  talker: SessionHandle,
  parentId: string,
  result: RunResult,
  partial: string | undefined,
  resultNotice: string,
  emit: (event: Event) => void,
): void {
  // Failure is already known locally; avoid duplicate error bubbles or empty stopped messages.
  const text = workerHaltFallback(result, partial);
  if (text.trim().length === 0) return;
  talker.appendHistory?.(
    { role: "user", content: `${workerNotice.trim()}\n\n${resultNotice}`, synthetic: true },
    { role: "assistant", content: text, reasoning: "", toolCalls: [] },
  );
  emit({ type: "message.started", sessionId: parentId });
  emit({
    type: "message.finished",
    sessionId: parentId,
    text,
    reasoning: "",
    toolCalls: [],
    complete: false,
  });
}

export async function steerWorker(input: {
  worker: SessionHandle;
  workerId: string;
  workerOptions: SessionOptions;
  acceptance: ConversationAcceptance;
  attachmentsRelay: WorkerAttachmentRelay;
  message: string;
  attachments?: readonly WorkerAttachment[];
}): Promise<unknown> {
  const attached = await input.attachmentsRelay.resolveForWorker(
    input.attachments,
    input.workerId,
    input.workerOptions,
  );
  const steerText = appendAttachmentsNote(input.message, attached.noteSection);
  input.acceptance.reopen(steerText);
  return input.worker.send({
    type: "queue.add",
    text: steerText,
    mode: "steer",
    ...(attached.attachments ? { attachments: attached.attachments } : {}),
    ...(attached.attachmentSnapshot ? { attachmentSnapshot: attached.attachmentSnapshot } : {}),
  });
}

export function buildWorkerSessionOptions(input: {
  role: SessionOptions;
  ledger: RunBudget;
  acceptance: ConversationAcceptance;
  permissionIntent: () => string | undefined;
  parentId: string;
  workerId: string;
  queue?: SerializedQueue;
  childEvents: readonly { seq: number; event: SessionEvent }[];
  onEvent: () => Promise<void>;
}): SessionOptions {
  const { role, ledger, acceptance, permissionIntent, parentId, workerId, queue, childEvents } =
    input;
  return {
    ...role,
    taskBudget: ledger,
    completionGuard: () =>
      acceptance.state && !acceptance.state.legacy && acceptance.unmet()
        ? acceptance.markdown()
        : undefined,
    permissionIntent,
    approvalSessionId: parentId,
    sessionId: workerId,
    ...(role.pages
      ? {
          pages: (id: string) =>
            role.pages?.(id, parentId) as import("../core/pages/writer").PageSink,
        }
      : {}),
    ...(queue ? { queue } : {}),
    loadHistory: async () => replayMessages(childEvents).messages,
    onEvent: input.onEvent,
    externalBudgetExhausted: () => ledger.stopReason(),
  };
}

export function buildTalkerSessionOptions(input: {
  role: SessionOptions;
  ledger: RunBudget;
  parentId: string;
  onEvent: () => Promise<void>;
  completionGuard: () => string | undefined;
  takeNotices?: SessionOptions["takeNotices"];
}): SessionOptions {
  return {
    ...input.role,
    taskBudget: input.ledger,
    externalBudgetExhausted: () => input.ledger.stopReason(),
    sessionId: input.parentId,
    ...(input.takeNotices ? { takeNotices: input.takeNotices } : {}),
    onEvent: input.onEvent,
    completionGuard: input.completionGuard,
  };
}
