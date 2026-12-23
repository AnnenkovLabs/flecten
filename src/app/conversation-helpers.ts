import { formatQuestionAnswers } from "../../shared/question";
import { accountingChanged } from "../core/session/run-accounting";
import type { SessionHandle } from "../core/session/session";
import type { Command, Event, RunResult } from "../core/types";

/** Checks whether a parent, Worker, or nested subagent event updated the shared task budget. */
export function conversationBudgetChanged(event: Event): boolean {
  if (event.type === "task.budget") return false;
  const inner =
    event.type === "worker.event"
      ? event.event.type === "subagent.event"
        ? event.event.event
        : event.event
      : event.type === "subagent.event"
        ? event.event
        : undefined;
  return accountingChanged(event) || inner?.type === "task.budget";
}

type CompactReply = { compacted?: boolean; scheduled?: boolean; context?: unknown } | undefined;

/** Compacts only Worker's execution context; Talker always keeps its full conversation history. */
export async function compactConversation(
  worker: SessionHandle,
  command: Extract<Command, { type: "context.compact" }>,
): Promise<Record<string, unknown>> {
  const workerReply = (await worker.send(command)) as CompactReply;
  return {
    ...(workerReply ?? {}),
    compacted: Boolean(workerReply?.compacted),
    scheduled: Boolean(workerReply?.scheduled),
  };
}

/** Formats optional fallback assistant text when execution halts without waking Talker. */
export function workerHaltFallback(result: RunResult, partial: string | undefined): string {
  if (partial) {
    return `${partial}\n\nPartial result. Execution stopped: ${result.stopReason}.\n${result.summary}`;
  }
  return result.stopReason === "error" ? "" : result.summary;
}

/** Routes subagent and background-job commands across both Worker and Talker sessions. */
export async function routeSharedJobs(
  worker: SessionHandle,
  talker: SessionHandle,
  command: Extract<Command, { type: "subagent.stop" | "jobs.list" | "jobs.stop" }>,
): Promise<unknown> {
  if (command.type === "jobs.stop") {
    const w = (await worker.send(command)) as { job: unknown };
    return w.job ? w : talker.send(command);
  }
  const [w, t] = await Promise.all([worker.send(command), talker.send(command)]);
  return command.type === "subagent.stop"
    ? { stopped: (w as { stopped: boolean }).stopped || (t as { stopped: boolean }).stopped }
    : { jobs: [...(w as { jobs: unknown[] }).jobs, ...(t as { jobs: unknown[] }).jobs] };
}

export type WaiterCommand = Extract<
  Command,
  {
    type:
      | "approval.respond"
      | "approval.allowAll"
      | "approval.denyAll"
      | "question.respond"
      | "question.dismiss";
  }
>;

export function isWaiterCommand(command: Command): command is WaiterCommand {
  return (
    command.type === "approval.respond" ||
    command.type === "approval.allowAll" ||
    command.type === "approval.denyAll" ||
    command.type === "question.respond" ||
    command.type === "question.dismiss"
  );
}

/** Routes approval and interactive question responses to whichever session owns the request id. */
export async function routeWaiterCommand(
  worker: SessionHandle,
  talker: SessionHandle,
  command: WaiterCommand,
  onIdleWorkerBackgroundAnswer?: (prompt: string) => void,
): Promise<unknown> {
  if (command.type === "approval.allowAll" || command.type === "approval.denyAll") {
    const forWorker = command.ids.filter((id) => worker.waitsFor(id));
    const forTalker = command.ids.filter((id) => !worker.waitsFor(id));
    return Promise.all([
      talker.send({ ...command, ids: forTalker }),
      worker.send({ ...command, ids: forWorker }),
    ]);
  }
  if (
    command.type === "question.respond" &&
    worker.waitsFor(command.id) &&
    onIdleWorkerBackgroundAnswer
  ) {
    const pending = worker.peek().state?.questions?.find((entry) => entry.id === command.id);
    const resolved = await worker.send(command);
    if (resolved && pending?.background) {
      onIdleWorkerBackgroundAnswer(
        formatQuestionAnswers(
          pending.questions,
          command.answers,
          command.note,
          "Background question answered:",
        ),
      );
    }
    return resolved;
  }
  return worker.waitsFor(command.id) ? worker.send(command) : talker.send(command);
}

export function peekConversation(talker: SessionHandle, worker: SessionHandle) {
  const tPeek = talker.peek();
  const wPeek = worker.peek();
  return {
    ...tPeek,
    queue: tPeek.queue + wPeek.queue,
    jobs: tPeek.jobs + wPeek.jobs + Number(worker.isBusy()),
    approvals: tPeek.approvals + wPeek.approvals,
  };
}

/** A run that follows from a command keeps who wrote that command. */
export function authorOf(command: Command) {
  return command.type === "question.respond" && command.actor
    ? {
        actor: command.actor,
        ...(command.orchestrator ? { orchestrator: command.orchestrator } : {}),
      }
    : {};
}
