import { z } from "zod";
import { mutatedPaths } from "../loop/run-guards";
import type { SessionEvent, ToolCall, ToolResult } from "../types";
import type { ProgressObservation } from "./estimator";

const EDIT_TOOLS = new Set(["edit", "write", "apply_patch", "batch_exec"]);
const SHELL_TOOLS = new Set(["bash", "terminal"]);
/** Coordination and bookkeeping calls: they say nothing about how far the work is. */
const SILENT_TOOLS = new Set([
  "ask",
  "ask_talker",
  "context",
  "criterion",
  "jobs",
  "memory",
  "skill",
  "task",
  "tool_catalog",
  "worker",
]);
/** The loop stopped a repetition or gave up on a goal that stopped moving. */
const LOOP_REASONS = new Set(["repetition_loop", "goal_no_progress"]);
/** A completion attempt was sent back: by the critic or by open acceptance criteria. */
const REPAIR_REASONS = new Set(["critic_repair", "completion_deferred"]);

const TodoDataSchema = z.object({
  kind: z.literal("todo"),
  items: z.array(
    z.object({
      content: z.string(),
      status: z.enum(["pending", "in_progress", "completed", "cancelled"]),
    }),
  ),
});
const ShellDataSchema = z.object({ exitCode: z.number().nullable() });
const AbortedDataSchema = z.object({ aborted: z.literal(true) });

function planned(items: z.infer<typeof TodoDataSchema>["items"]): ProgressObservation {
  const completed = items.filter((item) => item.status === "completed").length;
  const open = items.filter((item) => item.status === "pending" || item.status === "in_progress");
  const step = open.find((item) => item.status === "in_progress") ?? open[0];
  return {
    type: "planned",
    completed,
    remaining: open.length,
    ...(step ? { step: step.content } : {}),
  };
}

/** What a finished tool call proves, read from its name and typed result; nothing for bookkeeping. */
export function toolEvidence(call: ToolCall, result: ToolResult): ProgressObservation | undefined {
  if (call.name === "todo") {
    const todo = TodoDataSchema.safeParse(result.data);
    return todo.success ? planned(todo.data.items) : undefined;
  }
  if (call.name === "done") return result.ok ? { type: "claimed" } : undefined;
  if (SILENT_TOOLS.has(call.name)) return undefined;
  const shell = SHELL_TOOLS.has(call.name) ? ShellDataSchema.safeParse(result.data) : undefined;
  if (!result.ok) {
    // A call the user cancelled is not the agent failing.
    if (AbortedDataSchema.safeParse(result.data).success) return undefined;
    return shell?.success && shell.data.exitCode !== null
      ? { type: "checked", passed: false }
      : { type: "tool_failed" };
  }
  if (EDIT_TOOLS.has(call.name)) {
    const paths = mutatedPaths(call, result);
    return paths.length > 0 ? { type: "edited", paths } : undefined;
  }
  if (shell) {
    // Background jobs and terminal reads carry no exit code: nothing finished yet.
    return shell.success && shell.data.exitCode === 0
      ? { type: "checked", passed: true }
      : undefined;
  }
  return { type: "explored" };
}

/** What one event of the working session, or of its subagents, says about the task. */
export function sessionEvidence(event: SessionEvent): ProgressObservation | undefined {
  switch (event.type) {
    case "tool.finished":
      return toolEvidence(event.call, event.result);
    case "subagent.event": {
      // A child's edits are edits of this task; its own bookkeeping stays with the child.
      if (event.event.type !== "tool.finished") return undefined;
      const evidence = toolEvidence(event.event.call, event.event.result);
      return evidence?.type === "edited" ? evidence : undefined;
    }
    case "subagent.finished":
      if (event.cancelled) return undefined;
      return event.result.ok ? { type: "milestone" } : { type: "tool_failed" };
    case "context.compacted":
      return event.page === undefined ? undefined : { type: "milestone" };
    case "provider.retry":
      return { type: "attention", kind: "retrying", until: event.until };
    case "turn.started":
      return { type: "recovered", kind: "retrying" };
    case "turn.finished":
      if (LOOP_REASONS.has(event.reason)) return { type: "attention", kind: "looping" };
      if (REPAIR_REASONS.has(event.reason)) return { type: "reopened", reason: "repairing" };
      return undefined;
    default:
      return undefined;
  }
}
