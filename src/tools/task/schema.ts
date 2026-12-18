import { z } from "zod";
import description from "../../../prompts/subagents/task.md" with { type: "text" };

const chatFields = {
  id: z
    .string()
    .min(1)
    .optional()
    .describe("Exact instance name or id from list, or team for group messages and history"),
  message: z.string().min(1).max(4000).optional(),
  replyTo: z.string().min(1).optional(),
  before: z.string().min(1).optional(),
  limit: z.number().int().min(1).max(100).optional(),
  timeoutMs: z.number().int().min(1).max(600_000).optional(),
};
const operations = ["send", "history", "receive", "list"] as const;
const chat = z.object({ operation: z.enum(operations), ...chatFields }).strict();
const task = chat
  .extend({
    operation: z
      .enum([...operations, "run", "wait", "pause", "resume", "stop", "delete", "peers", "log"])
      .optional(),
    agent: z.string().trim().min(1).optional().describe("Registered role id for run"),
    prompt: z
      .string()
      .min(1)
      .optional()
      .describe("Objective, scope, constraints and required result"),
    context: z.string().optional(),
    background: z.boolean().optional(),
    allowPeers: z.boolean().optional(),
    offset: z.number().int().positive().optional().describe("First log line, starting at 1"),
  })
  .strict();

export type TaskArgs = z.infer<typeof task>;
function validate(input: TaskArgs, context: z.RefinementCtx) {
  const op = input.operation ?? "run";
  const required: (keyof TaskArgs)[] =
    op === "run" ? ["agent", "prompt"] : op === "list" || op === "receive" ? [] : ["id"];
  if (op === "send") required.push("message");
  if (op === "peers") required.push("allowPeers");
  for (const key of required) {
    const value = input[key];
    if (value === undefined || (typeof value === "string" && !value.trim()))
      context.addIssue({ code: "custom", path: [key], message: `${key} is required for ${op}` });
  }
  if (op === "history" && input.limit && input.limit > 10)
    context.addIssue({
      code: "custom",
      path: ["limit"],
      message: "Request at most 10 messages at once.",
    });
}

export const taskSpec = {
  name: "task",
  description: description.trim(),
  schema: task.superRefine(validate),
};
export const chatSchema = chat.superRefine(validate);
