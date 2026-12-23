import { z } from "zod";
import { MergeMethodSchema } from "../../../shared/git";

const GitHubFields = z.object({
  operation: z.enum([
    "view",
    "list",
    "diff",
    "logs",
    "create",
    "update",
    "comment",
    "reply",
    "review",
    "rerun",
    "merge",
    "watch",
    "unwatch",
  ]),
  number: z.number().int().positive().optional(),
  title: z.string().optional(),
  body: z.string().max(60_000).optional(),
  base: z.string().optional(),
  draft: z.boolean().optional(),
  state: z.enum(["open", "closed", "merged", "all"]).optional(),
  query: z.string().optional(),
  labels: z.array(z.string()).optional(),
  reviewers: z.array(z.string()).optional(),
  threadId: z.string().optional(),
  resolved: z.boolean().optional(),
  verdict: z.enum(["approve", "request_changes", "comment"]).optional(),
  comments: z
    .array(
      z.object({
        path: z.string().min(1),
        line: z.number().int().positive(),
        body: z.string().min(1),
      }),
    )
    .optional(),
  check: z.string().optional(),
  method: MergeMethodSchema.optional(),
  headSha: z.string().optional(),
});

/** Checked with the arguments, so nobody is asked to confirm a merge of an unnamed pull request. */
function mergeNamed(args: z.infer<typeof GitHubFields>, context: z.RefinementCtx) {
  if (args.operation !== "merge") return;
  const missing = (["number", "method", "headSha"] as const).filter((field) => !args[field]);
  if (missing.length)
    context.addIssue({ code: "custom", message: `merge needs ${missing.join(", ")}.` });
}

export const GitHubToolSchema = GitHubFields.superRefine(mergeNamed);

export const SubagentGitHubToolSchema = GitHubFields.extend({
  operation: GitHubFields.shape.operation.exclude(["watch", "unwatch"]),
}).superRefine(mergeNamed);
