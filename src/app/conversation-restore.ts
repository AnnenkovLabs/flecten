import type { RunResult, SessionEvent } from "../core/types";

/** The last Worker result, from durable events and independently of the live loops. */
export function restoreWorkerResult(
  childEvents: readonly { event: SessionEvent }[],
  notices: Map<string, string>,
  accepted: boolean,
): RunResult | undefined {
  let lastResult: RunResult | undefined;
  const restoredResult = childEvents.findLast(
    ({ event }) => event.type === "session.finished",
  )?.event;
  if (restoredResult?.type === "session.finished") {
    lastResult = restoredResult.result;
  }
  const boundary = childEvents.findLast(
    ({ event }) =>
      event.type === "session.started" ||
      event.type === "session.finished" ||
      event.type === "run.interrupted",
  )?.event;
  if (boundary?.type === "run.interrupted" || boundary?.type === "session.started")
    notices.set(
      "interrupted",
      "Worker execution was interrupted. Inspect actual files and process state before resuming; previous completion is unconfirmed.",
    );
  if (!accepted && lastResult) lastResult = { ...lastResult, pass: false };
  return lastResult;
}
