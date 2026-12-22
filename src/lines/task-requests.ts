import { z } from "zod";
import { QuestionAnswerSchema } from "../../shared/question";

export const Delegate = z.object({
  project: z.string(),
  title: z.string().min(1).max(140),
  brief: z.string().min(1),
  attach: z.array(z.string()).max(8).optional(),
  sandbox: z.boolean().default(true),
  mode: z.enum(["standard", "sprint", "deep"]).optional(),
});
export const ReadTasks = z.enum(["projects", "list", "unfinished", "status"]);
export const TaskRequest = z.object({
  operation: ReadTasks.or(z.enum(["steer", "continue", "stop", "answer", "approve", "apply"])),
  project: z.string().optional(),
  sessionId: z.string().optional(),
  sandboxId: z.string().optional(),
  text: z.string().optional(),
  all: z.boolean().optional(),
  approvalId: z.string().optional(),
  questionId: z.string().optional(),
  answers: QuestionAnswerSchema.array().optional(),
  decision: z.enum(["allow_once", "deny"]).optional(),
  feedback: z.string().optional(),
});
