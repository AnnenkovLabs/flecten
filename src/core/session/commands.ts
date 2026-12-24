import { formatQuestionAnswers, formatQuestionDismissal } from "../../../shared/question";
import { approvedPlan, isHeld, setApprovedPlan, setHold } from "../../security/holds";
import { jobView } from "../../tools/jobs/view";
import type { Command } from "../types";
import { compactCommand } from "./compact-command";
import { sessionAttachments } from "./media";
import { invokeModuleSurface } from "./module-surface";
import { lastUsedTarget } from "./run-input";
import type { SessionRuntime } from "./runtime";

/** Answers every command except `run`, which the session handles itself. */
export async function dispatch(
  runtime: SessionRuntime,
  command: Exclude<Command, { type: "run" }>,
): Promise<unknown> {
  const { options, queue, steering, approvals, compaction } = runtime;
  switch (command.type) {
    case "modules.invoke":
      return invokeModuleSurface(runtime, command.input);
    case "stop": {
      if (command.target === "worker") return { stopped: false };
      const compacting = compaction.cancel();
      const active = runtime.active();
      if (!active) return { stopped: compacting };
      if (command.mode === "graceful") active.stop.abort("stopped");
      else active.controller.abort("stopped");
      return { stopped: true, mode: command.mode ?? "force" };
    }
    case "queue.add": {
      const existing = command.id ? queue.list().find((item) => item.id === command.id) : undefined;
      if (existing) return { item: existing, queue: queue.list() };
      const sessionId = runtime.reserveSessionId();
      const snapshot =
        command.attachmentSnapshot ??
        (command.attachments?.length && options.saveMedia
          ? (
              await sessionAttachments(command.attachments, sessionId, options, undefined, {
                inlineSource: command.inlineImages
                  ? { text: command.text, images: command.inlineImages }
                  : undefined,
              })
            ).snapshot
          : undefined);
      const item = queue.add(
        command.text,
        runtime.active()?.summaryWake ? "queue" : (command.mode ?? "queue"),
        command.attachments,
        command.id,
        command.contexts,
        snapshot,
        command.actor,
        command.voiceShare,
        command.orchestrator,
        command.surface,
      );
      if (item.mode === "steer" && item.state === "pending") steering.push(item);
      await runtime.saveQueue();
      return { item, queue: queue.list() };
    }
    case "queue.edit": {
      const item = queue.edit(command.id, command.text);
      if (item.mode === "steer") steering.push(item);
      await runtime.saveQueue();
      return { item, queue: queue.list() };
    }
    case "queue.remove": {
      const removed = queue.remove(command.id);
      const cancelled = { ...removed, state: "cancelled" as const };
      steering.push(cancelled);
      await runtime.saveQueue();
      return { item: cancelled, queue: queue.list() };
    }
    case "queue.send": {
      const item = queue.promote(command.id);
      steering.push(item);
      await runtime.saveQueue();
      return { item, queue: queue.list() };
    }
    case "approval.respond":
      return approvals.respond(command.id, command.decision, command.feedback);
    case "approval.allowAll":
      return Promise.all(command.ids.map((id) => approvals.respond(id, "allow_once"))).then(
        (results) => results.flatMap((result) => result ?? []),
      );
    case "approval.denyAll":
      return Promise.all(command.ids.map((id) => approvals.respond(id, "deny"))).then((results) =>
        results.flatMap((result) => result ?? []),
      );
    case "question.respond": {
      const pending = runtime.questions.get(command.id);
      const resolution = runtime.questions.respond(command.id, command.answers, command.note);
      if (resolution && pending?.background) {
        const text = formatQuestionAnswers(
          pending.questions,
          resolution.answers,
          resolution.note,
          "Background question answered:",
        );
        if (runtime.busy()) {
          const mode = runtime.active()?.summaryWake ? "queue" : "steer";
          const item = addAnswer(queue, text, mode, command);
          if (item.mode === "steer" && item.state === "pending") steering.push(item);
          await runtime.saveQueue();
        } else if (options.role !== "worker") {
          addAnswer(queue, text, "queue", command);
          await runtime.saveQueue();
        }
      }
      return resolution;
    }
    case "question.dismiss": {
      const pending = runtime.questions.get(command.id);
      const resolution = runtime.questions.dismiss(command.id, command.note);
      if (resolution && pending?.background && runtime.busy()) {
        const text = formatQuestionDismissal(pending.questions, resolution.note);
        const item = queue.add(text, runtime.active()?.summaryWake ? "queue" : "steer");
        if (item.mode === "steer" && item.state === "pending") steering.push(item);
        await runtime.saveQueue();
      }
      return resolution;
    }
    case "tool.cancel":
      return { cancelled: runtime.calls.cancel(command.callId) };
    case "plan.set": {
      const sessionId = runtime.sessionId();
      if (!sessionId) throw new Error("This chat has not started yet.");
      const { active, approved } = command;
      if (isHeld(sessionId, "plan") !== active || approvedPlan(sessionId) !== approved) {
        setHold(sessionId, "plan", active);
        setApprovedPlan(sessionId, approved);
        runtime.emit({
          type: "plan.changed",
          sessionId,
          active,
          ...(approved ? { approved } : {}),
        });
      }
      return { active: command.active };
    }
    case "subagent.message":
      return runtime.subagents.post(command.message);
    case "subagent.stop":
      return { stopped: runtime.subagents.stop(command.id) };
    case "jobs.list":
      return { jobs: runtime.terminals.listJobs().map((job) => jobView(job.snapshot())) };
    case "jobs.stop": {
      const job = await runtime.terminals.stopJob(command.id);
      return { job: job ? jobView(job) : null };
    }
    case "checkpoint.list":
      return options.checkpoints?.list() ?? [];
    case "checkpoint.diff":
      return options.checkpoints?.diff(command.id);
    case "checkpoint.restore": {
      const restored = await options.checkpoints?.restore(command.id, command.target ?? "before", {
        ...(command.expectedSessionId !== undefined
          ? { expectedSessionId: command.expectedSessionId }
          : {}),
        ...(command.force ? { force: true } : {}),
        ...(command.includeProtected ? { includeProtected: true } : {}),
        ...(command.paths && command.paths.length > 0 ? { paths: command.paths } : {}),
      });
      runtime.reads().clear();
      return restored;
    }
    case "context.compact":
      return compactCommand(runtime, command);
    case "status":
      return status(runtime);
  }
}

/** A background answer becomes a message, written by whoever answered. */
function addAnswer(
  queue: SessionRuntime["queue"],
  text: string,
  mode: "steer" | "queue",
  by: Pick<Extract<Command, { type: "question.respond" }>, "actor" | "orchestrator">,
) {
  const none = undefined;
  return queue.add(text, mode, none, none, none, none, by.actor, none, by.orchestrator);
}

/** The permission engine is shared by every task; a task reports only the calls it waits on. */
function ownApprovals(runtime: SessionRuntime) {
  const own = new Set(runtime.approvals.pendingIds());
  return (runtime.options.permissions?.pending() ?? []).filter((entry) => own.has(entry.id));
}

function status(runtime: SessionRuntime): Record<string, unknown> {
  const { options } = runtime;
  const active = runtime.active();
  const lastUsed = lastUsedTarget(options.provider);
  const sessionId = active?.sessionId ?? runtime.sessionId();
  return {
    sessionState: runtime.state(),
    running: runtime.busy(),
    sessionId,
    turns: active?.turns ?? 0,
    usage: active?.usage ?? { input: 0, output: 0, cached: 0 },
    ...(active ? { budget: active.budget.view() } : {}),
    ...(options.taskBudget ? { taskBudget: options.taskBudget.view() } : {}),
    provider: options.providerId,
    model: options.model,
    cwd: options.cwd,
    ...(lastUsed ? { lastUsed } : {}),
    ...(options.promptStamp ? { system: options.promptStamp } : {}),
    goal: runtime.goal()?.toStatus(),
    context: runtime.compaction.reading(sessionId, runtime.history()),
    queue: runtime.queue.list().filter((item) => item.state === "pending"),
    steering: runtime.steering.hasPending(),
    approvals: ownApprovals(runtime),
    calls: runtime.calls.running(),
    jobs: runtime.terminals.listJobs().map((job) => jobView(job.snapshot())),
  };
}

export function shouldWakeFromCommand(
  runtime: SessionRuntime,
  command: Exclude<Command, { type: "run" }>,
): { mode: "steer" | "any"; clearHold: boolean; itemId?: string } | undefined {
  if (
    command.type === "queue.add" &&
    (command.mode === "steer" || !runtime.busy()) &&
    runtime.options.role === "talker"
  ) {
    return { mode: command.mode === "steer" ? "steer" : "any", clearHold: false };
  }
  if (command.type === "queue.send" && !runtime.busy()) {
    return { mode: "any", clearHold: true, itemId: command.id };
  }
  if (
    command.type === "question.respond" &&
    !runtime.busy() &&
    runtime.options.role !== "worker" &&
    runtime.questions.get(command.id)?.background
  ) {
    return { mode: "any", clearHold: true };
  }
  return undefined;
}

export function runCommandExtras(command: Extract<Command, { type: "run" }>) {
  return {
    ...(command.attachmentSnapshot ? { attachmentSnapshot: command.attachmentSnapshot } : {}),
    ...(command.contexts ? { contexts: command.contexts } : {}),
    ...(command.inlineImages ? { inlineImages: command.inlineImages } : {}),
    ...(command.resumed ? { resumed: true } : {}),
    ...(command.continuation ? { continuation: true } : {}),
    ...(command.internal ? { internal: true } : {}),
    ...(command.actor ? { actor: command.actor } : {}),
    ...(command.orchestrator ? { orchestrator: command.orchestrator } : {}),
    ...(command.startedBy ? { startedBy: command.startedBy } : {}),
    ...(command.difficulty ? { difficulty: command.difficulty } : {}),
    ...(command.summaryWake ? { summaryWake: true as const } : {}),
    ...(command.voiceShare === undefined ? {} : { voiceShare: command.voiceShare }),
    ...(command.surface === undefined ? {} : { surface: command.surface }),
  };
}
