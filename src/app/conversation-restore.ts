import type { Event, RunResult, SessionEvent } from "../core/types";

/** Restore review authority from durable events independently of the live loops. */
export function restoreWorkerResult(
  events: readonly Event[],
  childEvents: readonly { event: SessionEvent }[],
  notices: Map<string, string>,
  accepted: boolean,
): RunResult | undefined {
  let lastResult: RunResult | undefined;
  const restoredResult = childEvents.findLast(
    ({ event }) => event.type === "session.finished",
  )?.event;
  if (restoredResult?.type === "session.finished") {
    const workerEnd = events.findLastIndex(
      (event) => event.type === "worker.event" && event.event.type === "session.finished",
    );
    const turnStart = Math.max(
      0,
      events
        .slice(0, workerEnd + 1)
        .findLastIndex(
          (event) =>
            event.type === "session.started" &&
            !event.internal &&
            !event.resumed &&
            !event.continuation &&
            event.role !== "worker" &&
            event.actor !== "twin",
        ),
    );
    const reviewed = events
      .slice(workerEnd + 1)
      .some(
        (event) =>
          event.type === "twin.activity" &&
          event.activity.phase === "final" &&
          (event.activity.state === "pass" || event.activity.state === "exhausted"),
      );
    const twinEvents = events
      .slice(turnStart)
      .filter(
        (event): event is Extract<Event, { type: "twin.activity" }> =>
          event.type === "twin.activity" &&
          (event.activity.phase === "prepare" ||
            event.activity.phase === "checkpoint" ||
            event.activity.phase === "final"),
      );
    const latestTwin = twinEvents.at(-1);
    const usedTwin = latestTwin !== undefined && latestTwin.activity.state !== "disabled";
    lastResult =
      usedTwin && !reviewed ? { ...restoredResult.result, pass: false } : restoredResult.result;
    if (usedTwin && !reviewed)
      notices.set(
        "unconfirmed",
        "Twin acceptance was interrupted or unresolved. Recheck the current artifacts and resume the review before presenting completion.",
      );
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
