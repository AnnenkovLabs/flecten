import { z } from "zod";
import resultsDescription from "../../../../prompts/agent-tools/review_results.md" with {
  type: "text",
};
import startDescription from "../../../../prompts/agent-tools/review_start.md" with {
  type: "text",
};
import { REVIEW_PRESETS, type ReviewReply, type ReviewTarget } from "../../../../shared/review";
import type { ReviewRun } from "../../../../shared/review-run";
import { defineTool, type Tool } from "../../../tools/types";
import { redact } from "../../../util/redact";
import type { AgentHost } from "../host";
import { ok, reads, reply } from "./shared";

/** The lenses the review panel keeps on the board. */
const EVERYDAY_LENSES = [
  "correctness",
  "security",
  "performance",
  "maintainability",
  "tests",
] as const;
const FINDING_LIMIT = 30;

function runText(run: ReviewRun) {
  const open = run.findings.filter(
    (finding) =>
      finding.verification !== "refuted" &&
      finding.verification !== "duplicate" &&
      (finding.triage === "open" || finding.triage === "fixing"),
  );
  const running = run.jobs.filter((job) => job.status === "done").length;
  return [
    `# Review ${run.id}: ${run.status}`,
    ...(run.status === "running"
      ? [`Stage ${run.stage}, ${running} of ${run.jobs.length} agents done. Ask again later.`]
      : []),
    ...(run.error ? [`Error: ${run.error}`] : []),
    ...(run.verdict ? [`Verdict: ${run.verdict}, score ${run.score ?? "none"}`] : []),
    ...(run.incomplete && run.status !== "running"
      ? ["Parts were not reviewed, so this run cannot count as clean."]
      : []),
    ...(run.summary ? [run.summary] : []),
    `## Open findings (${open.length})`,
    ...open
      .slice(0, FINDING_LIMIT)
      .map(
        (finding) =>
          `- [${finding.severity}] ${finding.title} (${finding.file}:${finding.startLine})\n  ${finding.body}${finding.suggestion ? `\n  Suggestion: ${finding.suggestion}` : ""}`,
      ),
    ...(open.length > FINDING_LIMIT
      ? [`And ${open.length - FINDING_LIMIT} more in the Code review view.`]
      : []),
  ].join("\n");
}

export function reviewTools(host: AgentHost): Tool[] {
  const shared = { ...reads, loading: "rare" as const };
  return [
    defineTool({
      ...shared,
      name: "review_start",
      description: startDescription.trim(),
      schema: z.strictObject({
        target: z
          .enum([...REVIEW_PRESETS, "project"])
          .optional()
          .describe("What to review. Default: uncommitted."),
        paths: z
          .array(z.string().min(1).max(400))
          .min(1)
          .max(60)
          .optional()
          .describe("Files, folders or globs to review as they stand, instead of a target."),
        focus: z.string().min(1).max(4000).optional().describe("What the reviewers should check."),
      }),
      async execute(args) {
        const target: ReviewTarget = args.paths
          ? { kind: "paths", paths: args.paths }
          : { kind: args.target ?? "uncommitted" };
        const { review } = await reply<{ review: ReviewReply }>(host, "review.start", {
          target,
          lenses: EVERYDAY_LENSES.map((id) => ({ kind: "builtin", id })),
          mode: "single",
          ...(args.focus ? { note: args.focus } : {}),
        });
        return ok(
          `Review ${review.run?.id} of ${args.paths?.join(", ") ?? args.target ?? "uncommitted"} started. It runs in the background; call review_results for the findings. The user follows it in Code review in the sidebar.`,
        );
      },
    }),
    defineTool({
      ...shared,
      name: "review_results",
      description: resultsDescription.trim(),
      schema: z.strictObject({
        id: z.string().min(1).optional().describe("Run id. Default: the newest run."),
      }),
      provenance: () => ({ source: "file", ref: "code review" }),
      async execute({ id }) {
        let wanted = id;
        if (!wanted) {
          const { review } = await reply<{ review: ReviewReply }>(host, "review.list");
          wanted = review.runs?.toSorted((a, b) => b.createdAt.localeCompare(a.createdAt))[0]?.id;
        }
        if (!wanted) return ok("No review has run in this project yet.");
        const { review } = await reply<{ review: ReviewReply }>(host, "review.get", { id: wanted });
        return ok(review.run ? redact(runText(review.run)) : "That review run was not found.");
      },
    }),
  ];
}
