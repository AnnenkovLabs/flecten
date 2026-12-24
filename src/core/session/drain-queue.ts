import type { QueueItem, QueueItemMode } from "../queue/types";
import type { Command, RunResult, SessionId } from "../types";
import { failureEvent, messageOf } from "./failure";
import type { SessionOptions } from "./options";
import type { RunExtras, SessionRuntime } from "./runtime";

export interface QueueWake {
  mode: "steer" | "any";
  clearHold: boolean;
  itemId?: string;
}

export function resolveCommandWake(
  runtime: SessionRuntime,
  command: Exclude<Command, { type: "run" }>,
  preWake: QueueWake | undefined,
): QueueWake | undefined {
  if (preWake) return preWake;
  if (command.type === "queue.send" && !runtime.busy()) {
    return { mode: "any", clearHold: true, itemId: command.id };
  }
  // Messages sent during an idle compaction go out right after it.
  if (command.type === "context.compact" && !runtime.busy()) {
    return { mode: "any", clearHold: false };
  }
  return undefined;
}

export function followUpMode(
  reason: RunResult["stopReason"],
  role: SessionOptions["role"],
  summaryWake: boolean,
  hasImmediate = false,
): QueueItemMode | "any" | undefined {
  if (summaryWake && reason === "max_turns") return "any";
  if (reason === "done" || reason === "end")
    return role === "talker" || summaryWake || hasImmediate ? "any" : "queue";
  if ((role === "talker" || hasImmediate) && reason === "max_turns") return "steer";
}

export function hasDispatchedPending(runtime: SessionRuntime): boolean {
  return runtime.queue
    .list()
    .some((item) => item.state === "pending" && item.dispatchedAt !== undefined);
}

export function settleQueueAfterRun(
  runtime: SessionRuntime,
  result: RunResult,
  summaryWake: boolean,
  aborted: boolean,
  holdQueue: boolean,
  start: (mode: QueueItemMode | "any") => void,
  publish: () => void,
): void {
  const mode = followUpMode(
    result.stopReason,
    runtime.options.role,
    summaryWake,
    hasDispatchedPending(runtime),
  );
  if (mode && !aborted && !holdQueue) {
    start(mode);
    return;
  }
  if (runtime.queue.clearDispatched()) {
    void runtime.saveQueue();
    publish();
  }
}

function launchQueueItem(
  runtime: SessionRuntime,
  sessionId: SessionId,
  next: QueueItem,
  run: (item: QueueItem, extras: RunExtras) => Promise<RunResult>,
): Promise<RunResult | undefined> {
  runtime.steering.push(next);
  void runtime.saveQueue();
  return run(next, {
    queueId: next.id,
    writtenAt: next.createdAt,
    ...(next.voiceShare === undefined ? {} : { voiceShare: next.voiceShare }),
    ...(next.surface === undefined ? {} : { surface: next.surface }),
    ...(next.actor ? { actor: next.actor } : {}),
    ...(next.orchestrator ? { orchestrator: next.orchestrator } : {}),
    ...(next.attachmentSnapshot ? { attachmentSnapshot: next.attachmentSnapshot } : {}),
    ...(next.contexts ? { contexts: next.contexts } : {}),
  }).catch((error: unknown) => {
    if (runtime.queue.list().some((item) => item.id === next.id && item.state === "sending")) {
      runtime.queue.markCancelled(next.id);
      void runtime.saveQueue();
    }
    runtime.emit(failureEvent(sessionId, error, messageOf(error)));
    return undefined;
  });
}

/** Transfer an undelivered queue item to a fresh turn without exposing an async idle gap. */
export function drainQueue(
  runtime: SessionRuntime,
  sessionId: SessionId,
  mode: QueueItemMode | "any",
  run: (item: QueueItem, extras: RunExtras) => Promise<RunResult>,
  itemId?: string,
): Promise<RunResult | undefined> | undefined {
  if (runtime.busy()) return;
  const next = itemId ? runtime.queue.takeById(itemId) : runtime.queue.takeNext(mode);
  if (!next) return;
  return launchQueueItem(runtime, sessionId, next, run);
}
