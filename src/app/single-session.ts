import { createEventBus } from "../core/session/event-bus";
import { isPersistentEvent, SessionPersistence } from "../core/session/persistence";
import { createSession, type SessionOptions } from "../core/session/session";
import type { Command, Event } from "../core/types";
import { conversationBudget } from "./conversation-budget";
import { markDelegation } from "./line-origin";
import { SessionTwinDriver, type TwinRuntime } from "./session-twin";
import { TaskProgressTracker } from "./task-progress-tracker";

/** Single-role chats keep the same durable budget and Twin clone driver as Talker/Worker conversations. */
export function createSingleSession(
  options: SessionOptions & { twin?: TwinRuntime },
  events: readonly Event[],
) {
  const ledger = conversationBudget(options, events);
  const bus = createEventBus();
  // One ordered writer for the source event, its derived snapshots and asynchronous Twin events.
  const persistence = new SessionPersistence(options, (error) =>
    bus.emit({
      type: "error",
      code: "log_failed",
      message: String(error),
      ...(options.sessionId ? { sessionId: options.sessionId } : {}),
    }),
  );
  const persisted = () => persistence.flush();
  const publish = (event: Event) => {
    if (isPersistentEvent(event)) persistence.event(event);
    bus.emit(event);
  };
  const tracker = new TaskProgressTracker("single", events, publish);
  let twinDriver: SessionTwinDriver | undefined;
  const session = createSession(
    {
      ...options,
      reviewedOutside: async () => (await twinDriver?.reviews()) ?? false,
      progressProbe: tracker.probe,
      taskBudget: ledger,
      onEvent: persisted,
      externalBudgetExhausted: () => ledger.stopReason(),
    },
    events,
  );
  twinDriver = new SessionTwinDriver(
    {
      ...(options.twin ? { twin: options.twin } : {}),
      sessionId: () => session.getSessionId() ?? options.sessionId ?? "default",
      ledger,
      emit: publish,
      onMainFinal: (result, review) => tracker.reviewed(result, review),
      sendToChat: (command) => {
        if (command.type !== "run" || command.sessionId) return session.send(command);
        const sessionId = session.getSessionId() ?? options.sessionId;
        return session.send(sessionId ? { ...command, sessionId } : command);
      },
    },
    events,
  );
  session.subscribe((event) => {
    markDelegation(event);
    publish(event);
    tracker.note(event);
    twinDriver?.note(event);
    if (!options.twin && event.type === "session.finished")
      tracker.reviewed(event.result, { outcome: "skip" });
  });
  return {
    ...session,
    async send(command: Command): Promise<unknown> {
      if (command.type === "status") {
        return {
          ...((await session.send(command)) as object),
          twin: { running: twinDriver?.isBusy() ?? false },
        };
      }
      if (command.type === "stop" && !command.target) {
        tracker.stopReview();
        twinDriver?.stop();
      }
      return session.send(command);
    },
    subscribe: bus.subscribe,
    async flush() {
      await session.flush();
      await persisted();
    },
    update(next: Partial<SessionOptions>) {
      if (next.budgets)
        ledger.setLimits({
          maxTokens: next.budgets.maxTokens,
          maxCostUsd: next.budgets.maxCostUsd,
        });
      if (next.onEvent) options.onEvent = next.onEvent;
      session.update({ ...next, onEvent: persisted });
    },
    async dispose() {
      twinDriver?.dispose();
      await session.dispose();
      tracker.stopReview();
      await persisted();
    },
  };
}
