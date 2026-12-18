import type { SubagentRunner } from "../../core/subagents/runner";
import { type Task, taskState } from "../../core/subagents/tasks";
import type { SubagentChildRunner, SubagentUsage } from "../../core/subagents/types";
import type { ToolResult } from "../../core/types";
import { abortable } from "../../util/abort";
import { defineTool, type ToolContext } from "../types";
import { taskLog } from "./log";
import { type TaskArgs, taskSpec } from "./schema";

export interface SubagentInvocation {
  runner: SubagentRunner;
  runChild: SubagentChildRunner;
  signal?: AbortSignal;
}

export type SubagentRunnerFactory = (context: ToolContext) => SubagentInvocation;

export interface TaskToolContext extends ToolContext {
  subagentRunnerFactory?: SubagentRunnerFactory;
}

export interface SubagentTaskData {
  kind: "subagent";
  agent: string;
  data?: unknown;
  usage: SubagentUsage;
  error?: string;
}

export async function runTask(args: TaskArgs, context: ToolContext): Promise<ToolResult> {
  const tasks = context.subagents;
  const signal = context.waitSignal
    ? AbortSignal.any([context.signal, context.waitSignal])
    : context.signal;
  if (signal.aborted) return fail("Task cancelled before starting subagent.");
  const op = args.operation ?? "run";
  if (op === "list") return { ok: true, output: JSON.stringify(tasks?.list() ?? []) };
  if (op !== "run") {
    if (!tasks) return fail("No subagent session.");
    if (op === "send" || op === "history" || op === "receive") {
      try {
        return { ok: true, output: await tasks.communicate({ ...args, operation: op }, signal) };
      } catch (error) {
        return fail(error instanceof Error ? error.message : String(error));
      }
    }
    const task = args.id ? tasks.get(args.id) : undefined;
    if (!task) return fail("Unknown subagent. Use operation=list.");
    if (op === "log") return taskLog(task.info, args, context);
    if (op === "wait") return waitForTask(task, context, signal, args.timeoutMs);
    if (op === "delete") {
      await abortable(tasks.delete(task), signal);
      return status(task, "deleted");
    }
    if (op === "peers" && args.allowPeers === undefined) return fail("allowPeers required.");
    const changed =
      op === "stop"
        ? tasks.stop(task.info.id)
        : op === "peers"
          ? tasks.control(task, { kind: "peers", allowed: !!args.allowPeers })
          : tasks.control(task, { kind: "pause", paused: op === "pause" });
    return changed ? status(task) : fail("Subagent is no longer running.");
  }
  if (!args.agent || !args.prompt)
    return { ok: false, output: "", error: "agent and prompt are required for run." };
  const factory = (context as TaskToolContext).subagentRunnerFactory;
  if (factory === undefined) {
    return {
      ok: false,
      output: "",
      error:
        "The task tool is unavailable: no subagent runner factory is configured in ToolContext.",
    };
  }

  const invocation = factory(context);
  if (context.subagents) {
    const task = context.subagents.start(
      {
        agent: args.agent,
        prompt: args.prompt,
        context: args.context,
        allowPeers: args.allowPeers,
      },
      invocation,
      context.sessionId,
      context.callId ?? `call_${crypto.randomUUID()}`,
    );
    return args.background ? status(task) : waitForTask(task, context, signal, args.timeoutMs);
  }
  const result = await invocation.runner.run(args.agent, args.prompt, {
    runChild: invocation.runChild,
    signal:
      invocation.signal === undefined
        ? context.signal
        : AbortSignal.any([context.signal, invocation.signal]),
    ...(args.context === undefined ? {} : { parentContext: args.context }),
  });

  return taskResult(args.agent, result);
}

function fail(error: string): ToolResult {
  return { ok: false, output: "", error };
}

function status(task: Task, state: string = taskState(task)): ToolResult {
  const { id, name, agent } = task.info;
  const data = { kind: "subagent", id, name, agent, state, allowPeers: task.inbox.peers };
  return { ok: true, output: JSON.stringify(data), data };
}

async function waitForTask(
  task: Task,
  context: ToolContext,
  signal: AbortSignal,
  timeoutMs = 60_000,
): Promise<ToolResult> {
  const inbox = context.subagents?.inbox;
  const deadline = performance.now() + timeoutMs;
  while (inbox && !task.result && !task.inbox.paused && !inbox.pending && !signal.aborted) {
    const remaining = Math.ceil(deadline - performance.now());
    if (remaining <= 0) break;
    await inbox.wait(signal, remaining).catch((error) => {
      if (!signal.aborted) throw error;
    });
  }
  if (!task.result) return status(task);
  const { id, name, agent } = task.info;
  inbox?.updates.delete(id);
  const result = taskResult(agent, task.result, id);
  return {
    ...result,
    notice: JSON.stringify({ id, name, agent, state: taskState(task) }),
    data: { ...(result.data as SubagentTaskData), name },
  };
}

function taskResult(
  agent: string,
  result: import("../../core/subagents/types").SubagentRunResult,
  id?: string,
): ToolResult {
  if (!result.ok) {
    const error = result.error ?? `Subagent "${agent}" failed.`;
    const data: SubagentTaskData = {
      kind: "subagent",
      agent,
      usage: result.usage,
      error,
    };
    return { ok: false, output: result.summary, error, data: { ...data, ...(id ? { id } : {}) } };
  }

  const data: SubagentTaskData = {
    kind: "subagent",
    agent,
    data: result.data,
    usage: result.usage,
  };
  return { ok: true, output: result.summary, data: { ...data, ...(id ? { id } : {}) } };
}

export const taskTool = defineTool({
  ...taskSpec,
  timeoutMs: (args) => (args.timeoutMs ?? 60_000) + 5000,
  execute: runTask,
});
