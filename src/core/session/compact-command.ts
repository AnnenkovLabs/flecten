// The session side of `context.compact`: the command itself and a request left over by a run.
import type { CompactionRequest } from "../loop/context";
import type { LoopEvent } from "../loop/types";
import type { Command, SessionId } from "../types";
import { mapLoopEvent } from "./loop-events";
import type { SessionRuntime } from "./runtime";

function emitter(runtime: SessionRuntime, sessionId: SessionId): (event: LoopEvent) => void {
  const { options } = runtime;
  return (event) => {
    runtime.emit(mapLoopEvent(event, sessionId));
    if (event.type === "usage") {
      const provider = event.provider ?? options.providerId;
      const model = event.model ?? options.model;
      const price =
        event.purpose === "translation"
          ? options.language?.price
          : (options.priceFor?.(provider, model) ??
            (provider === options.providerId && model === options.model
              ? options.price
              : undefined));
      options.taskBudget?.add(event.usage, price);
    }
    if (event.type === "usage.unavailable") options.taskBudget?.unavailable();
    if ((event.type === "usage" || event.type === "usage.unavailable") && options.taskBudget)
      runtime.emit({ type: "task.budget", sessionId, budget: options.taskBudget.view() });
  };
}

export async function compactCommand(
  runtime: SessionRuntime,
  command: Extract<Command, { type: "context.compact" }>,
): Promise<Record<string, unknown>> {
  const { compaction } = runtime;
  if (command.action === "cancel") return { cancelled: compaction.cancel() };
  // A chat reopened from disk has no history in memory until something asks for it.
  const history = runtime.busy() ? runtime.history() : await runtime.loadHistory();
  if (command.action !== "check" && compaction.running) return { compacted: false, running: true };
  const sessionId = runtime.sessionId();
  const short = !runtime.active() && !compaction.compactable(history);
  if (command.action === "check")
    return { compactable: !short, context: compaction.reading(sessionId, history) };
  if (sessionId === undefined || (history.length === 0 && !runtime.busy()))
    return { compacted: false };
  if (short && !runtime.busy()) return { compacted: false, reason: "nothing_to_compact" };
  const emit = emitter(runtime, sessionId);
  if (runtime.busy()) {
    compaction.schedule(command.focus, emit);
    return { scheduled: true };
  }
  const outcome = await compaction.compactIdle(
    sessionId,
    history,
    command.focus ? { focus: command.focus } : {},
    emit,
  );
  return {
    compacted: outcome.compacted,
    ...(outcome.reason ? { reason: outcome.reason } : {}),
    context: compaction.reading(sessionId, history),
  };
}

/**
 * A request scheduled during a run that ended before its next model step is carried out now,
 * and `done` waits for it. A stopped run drops the request instead.
 */
export function compactAfterRun(
  runtime: SessionRuntime,
  sessionId: SessionId,
  stopped: boolean,
  done: () => void,
): void {
  if (stopped) runtime.compaction.cancel();
  const request: CompactionRequest | undefined = runtime.compaction.take();
  if (!request) {
    done();
    return;
  }
  void runtime.compaction
    .compactIdle(sessionId, runtime.history(), request, emitter(runtime, sessionId))
    .then(done);
}
