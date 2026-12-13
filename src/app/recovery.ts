import type { HarnessConfig } from "../config/schema";
import type { Event } from "../core/types";
import { projectBranches } from "../store/events/branches";
import { readTolerant } from "../store/events/envelope";
import { listSessions } from "../store/events/read";
import { sessionPaths } from "../store/paths";
import { interruptedProgress } from "./task-progress-tracker";

export interface InterruptedRun {
  sessionId: string;
  /** The interrupted run was itself a resume: resuming again could loop on the same crash. */
  wasResumed: boolean;
}

const LIST_LIMIT = 10_000;

const INTERRUPTED_SUBAGENT_RESULT = {
  ok: false,
  summary: "Subagent process stopped before completion.",
  error: "Agent process stopped while this subagent was running.",
  usage: { input: 0, output: 0, cached: 0 },
};

function orphanedSubagents(
  events: readonly Event[],
): Array<{ id: string; sessionId: string; worker: boolean }> {
  const topOpen = new Map<string, string>();
  const workerOpen = new Map<string, string>();
  for (const event of events) {
    if (event.type === "subagent.started") {
      topOpen.set(event.subagent.id, event.sessionId);
    } else if (event.type === "subagent.finished") {
      topOpen.delete(event.id);
    } else if (event.type === "worker.event") {
      if (event.event.type === "subagent.started") {
        workerOpen.set(event.event.subagent.id, event.event.sessionId);
      } else if (event.event.type === "subagent.finished") {
        workerOpen.delete(event.event.id);
      }
    }
  }
  return [
    ...[...topOpen.entries()].map(([id, sessionId]) => ({ id, sessionId, worker: false })),
    ...[...workerOpen.entries()].map(([id, sessionId]) => ({ id, sessionId, worker: true })),
  ];
}

/**
 * Runs that were active when the sidecar stopped. The index marks a session running at
 * session.started and clears it at session.finished, so a running mark at startup means
 * the process died mid-run. Each one gets a run.interrupted event in its log.
 */
export async function markInterrupted(
  cwd: string,
  persist: (event: Event) => Promise<void>,
  storage?: Pick<import("./session-storage").SessionStorage, "list" | "envelopes">,
): Promise<InterruptedRun[]> {
  const sessions = await (storage
    ? storage.list({ limit: LIST_LIMIT })
    : listSessions(cwd, { limit: LIST_LIMIT }));
  const interrupted: InterruptedRun[] = [];
  for (const session of sessions) {
    try {
      const stored = storage
        ? await storage.envelopes(session.id)
        : (await readTolerant(sessionPaths(cwd, session.id).events)).envelopes;
      const selected = projectBranches(stored);
      if (selected.pending) {
        // The process stopped between preparing an edit and recording its first user message.
        await persist({
          type: "history.selected",
          sessionId: session.id,
          branchId: selected.pending.parentBranchId,
        });
        continue;
      }
      const envelopes = selected.envelopes;
      const events = envelopes.map(({ event }) => event);
      const progress = interruptedProgress(events);
      if (progress) await persist(progress);
      for (const orphan of orphanedSubagents(events)) {
        const finished = {
          type: "subagent.finished" as const,
          sessionId: orphan.sessionId,
          id: orphan.id,
          result: INTERRUPTED_SUBAGENT_RESULT,
          cancelled: true,
        };
        await persist(
          orphan.worker
            ? { type: "worker.event", sessionId: session.id, event: finished }
            : { ...finished, sessionId: session.id },
        );
      }
      const workerEvents = events.flatMap((event) =>
        event.type === "worker.event" ? [event.event] : [],
      );
      const workerBoundary = workerEvents.findLast(
        (event) =>
          event.type === "session.started" ||
          event.type === "session.finished" ||
          event.type === "run.interrupted",
      );
      const workerInterrupted = workerBoundary?.type === "session.started";
      if (workerInterrupted)
        await persist({
          type: "worker.event",
          sessionId: session.id,
          event: {
            type: "run.interrupted",
            sessionId: workerBoundary.sessionId,
            at: Date.now(),
            reason: "Worker process stopped; inspect state before continuing.",
          },
        });
      if (session.running !== true && !workerInterrupted) continue;
      const lastStart = envelopes.findLast(({ event }) => event.type === "session.started")?.event;
      const wasResumed =
        (workerInterrupted && workerBoundary.resumed === true) ||
        (lastStart?.type === "session.started" && lastStart.resumed === true);
      await persist({
        type: "run.interrupted",
        sessionId: session.id,
        at: Date.now(),
        reason: "Agent process stopped while this run was active.",
      });
      interrupted.push({ sessionId: session.id, wasResumed });
    } catch {
      // One corrupt session or branch must not block recovery for remaining sessions.
    }
  }
  return interrupted;
}

/** Interrupted runs to resume on their own: on by default, once per crash, never in a loop. */
export function autoResumable(config: HarnessConfig, runs: readonly InterruptedRun[]) {
  if (config.sessions?.autoResume === false) return [];
  return runs.filter((run) => !run.wasResumed);
}
