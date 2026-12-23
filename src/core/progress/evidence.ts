import { z } from "zod";
import { mutatedPaths } from "../loop/run-guards";
import type { SessionEvent, ToolCall, ToolResult } from "../types";
import type { ProgressObservation } from "./estimator";

const EDIT_TOOLS = new Set(["edit", "write", "apply_patch", "notebook_edit", "batch_exec"]);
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
  "tool_search",
  "worker",
]);
/** The loop stopped a repetition or gave up on a goal that stopped moving. */
const LOOP_REASONS = new Set(["repetition_loop", "goal_no_progress", "tool_error_loop"]);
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
const ShellArgsSchema = z.object({
  op: z.literal("run").optional(),
  background: z.literal(false).optional(),
  verification: z.boolean().optional(),
});
const ShellDataSchema = z.object({
  exitCode: z.number().int().nullable(),
  verifiedOutputs: z.array(z.unknown()).optional(),
  outputVerification: z.literal("failed").optional(),
  shadowSpeculative: z.boolean().optional(),
});
const ChangedFiles = z.object({ files: z.number().int().positive() });
const ChangedShell = z.object({ checkpoint: ChangedFiles });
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
  if (call.name === "todo" && result.ok) {
    const todo = TodoDataSchema.safeParse(result.data);
    return todo.success ? planned(todo.data.items) : undefined;
  }
  if (call.name === "done") return undefined;
  if (SILENT_TOOLS.has(call.name)) return undefined;
  if (!result.ok && AbortedDataSchema.safeParse(result.data).success) return undefined;
  if (SHELL_TOOLS.has(call.name)) {
    const args = ShellArgsSchema.safeParse(call.args);
    const shell = ShellDataSchema.safeParse(result.data);
    if (args.success && shell.success) {
      const { exitCode, verifiedOutputs, outputVerification, shadowSpeculative } = shell.data;
      // Only the harness supplies an exit code. Neither a plan nor a command name proves a check.
      if (
        args.data.verification ||
        shadowSpeculative ||
        verifiedOutputs?.length ||
        outputVerification
      ) {
        return { type: "checked", passed: result.ok && exitCode === 0 };
      }
      if (result.ok && exitCode === null) return undefined;
    }
    if (ChangedShell.safeParse(result.data).success) return { type: "edited", paths: [] };
    if (!args.success) return undefined;
  }
  if (!result.ok) return { type: "tool_failed" };
  if (EDIT_TOOLS.has(call.name)) {
    const paths = mutatedPaths(call, result);
    return paths.length > 0 ? { type: "edited", paths } : undefined;
  }
  return { type: "activity" };
}

/** What one event of the working session, or of its subagents, says about the task. */
export function sessionEvidence(event: SessionEvent): ProgressObservation | undefined {
  switch (event.type) {
    case "job.finished":
      return ChangedFiles.safeParse(event.checkpoint).success
        ? { type: "edited", paths: [] }
        : undefined;
    case "guard.stuck":
      return { type: "attention", kind: "looping" };
    case "verification.finished":
      return { type: "checked", passed: event.exitCode === 0 };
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
      return event.result.ok ? { type: "activity" } : { type: "tool_failed" };
    case "context.compacted":
      return event.page === undefined ? undefined : { type: "activity" };
    case "provider.retry":
      return { type: "attention", kind: "retrying", until: event.until };
    case "turn.started":
      return { type: "recovered", kind: "retrying" };
    case "turn.finished":
      if (event.reason === "tool_use") return { type: "round" };
      if (LOOP_REASONS.has(event.reason)) return { type: "attention", kind: "looping" };
      if (REPAIR_REASONS.has(event.reason)) return { type: "reopened", reason: "repairing" };
      return undefined;
    default:
      return undefined;
  }
}
