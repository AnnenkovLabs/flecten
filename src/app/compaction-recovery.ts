import type { Event, LeafSessionEvent } from "../core/types";

/**
 * Closes every compaction a dead process announced and never ended, so a reopened chat does
 * not show it as running for ever.
 */
export function interruptedCompactions(sessionId: string, events: readonly Event[]): Event[] {
  const open = new Map<string, { event: LeafSessionEvent; worker: boolean }>();
  for (const stored of events) {
    const worker = stored.type === "worker.event";
    const event = stored.type === "worker.event" ? stored.event : stored;
    if (event.type === "context.compaction") {
      if (event.status === "scheduled" || event.status === "started")
        open.set(event.id, { event, worker });
      else open.delete(event.id);
    } else if (event.type === "context.compacted" && event.id) open.delete(event.id);
  }
  return [...open.values()].flatMap(({ event, worker }): Event[] => {
    if (event.type !== "context.compaction") return [];
    const ended = { ...event, status: "cancelled" as const, reason: "interrupted" as const };
    return [worker ? { type: "worker.event", sessionId, event: ended } : { ...ended, sessionId }];
  });
}
