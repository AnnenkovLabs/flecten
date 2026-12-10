import type { ReviewLens } from "../../../shared/review";
import type { ReviewJob } from "../../../shared/review-run";
import { redact } from "../../util/redact";
import {
  addUsage,
  concurrency,
  REVIEW_BUDGETS,
  type RunContext,
  runAgent,
  runPool,
} from "./agents";
import { type Candidate, normalizePath } from "./checks";
import { modelKey, type ReviewerPlan } from "./plan";
import { reviewerPrompt } from "./prompt";
import { buildReviewerSystemPrompt } from "./prompts";
import { ReviewerOutputSchema, toSeverity } from "./schemas";
import { clip } from "./text";

const MAX_REVIEWER_NOTES = 12;
const ERROR_LENGTH = 400;
const NOTE_LENGTH = 600;
const REASON_LENGTH = 200;

export interface ReviewersResult {
  candidates: Candidate[];
  /** Files at least one reviewer read. */
  reviewed: Set<string>;
  /** Files reviewers said they left unread, with the reason. */
  declared: Map<string, string>;
  failed: number;
}

/** The lens a job or a finding is filed under: a built-in id or a custom title. */
export function lensKey(lens: ReviewLens | undefined): string {
  if (!lens) return "";
  return lens.kind === "builtin" ? lens.id : lens.title;
}

export function reviewerJob(plan: ReviewerPlan): ReviewJob {
  return {
    id: plan.id,
    role: "reviewer",
    lens: plan.stance === "panel" ? lensKey(plan.lenses[0]) : "",
    model: modelKey(plan.model),
    ...(plan.shards > 1 ? { shard: plan.shard } : {}),
    status: "queued",
  };
}

/** Runs the reviewers of a plan and collects what they raised and what they covered. */
export async function runReviewers(
  ctx: RunContext,
  plans: readonly ReviewerPlan[],
  decisions: readonly string[],
): Promise<ReviewersResult> {
  const result: ReviewersResult = {
    candidates: [],
    reviewed: new Set(),
    declared: new Map(),
    failed: 0,
  };
  const jobs = new Map(ctx.run.jobs.map((job) => [job.id, job]));
  let notes = 0;
  await runPool(plans, concurrency(ctx.deps), async (plan) => {
    const job = jobs.get(plan.id);
    if (!job || ctx.signal.aborted) return;
    job.status = "running";
    await ctx.save();
    const report = await runAgent(ctx.deps, {
      role: "reviewer",
      id: plan.id,
      model: plan.model,
      system: buildReviewerSystemPrompt(plan, {
        rules: ctx.scope.rules,
        decisions,
        note: ctx.run.note,
        language: ctx.run.language,
        maxTurns: REVIEW_BUDGETS.reviewer.maxTurns,
      }),
      prompt: reviewerPrompt(ctx.scope, plan),
      schema: ReviewerOutputSchema,
      signal: ctx.signal,
    });
    addUsage(ctx.run, report.usage);
    if (ctx.signal.aborted) return;
    if (!report.ok) {
      job.status = "failed";
      job.error = redact(clip(report.error, ERROR_LENGTH));
      result.failed += 1;
      ctx.run.notes.push({ code: "reviewer-failed", detail: `${plan.id}: ${job.error}` });
      await ctx.save();
      return;
    }
    for (const item of report.data.findings) {
      result.candidates.push({
        title: item.title,
        severity: toSeverity(item.severity),
        confidence: item.confidence,
        file: normalizePath(item.file),
        startLine: item.startLine,
        endLine: item.endLine ?? undefined,
        evidence: item.evidence,
        body: item.body,
        suggestion: item.suggestion ?? undefined,
        preExisting: item.preExisting ?? undefined,
        lens: item.lens?.trim() || job.lens,
        reviewer: plan.id,
        model: modelKey(plan.model),
      });
    }
    for (const path of report.data.reviewed) result.reviewed.add(normalizePath(path));
    for (const item of report.data.skipped) {
      const reason = clip(item.reason?.trim() ?? "", REASON_LENGTH);
      result.declared.set(normalizePath(item.file), redact(reason));
    }
    const note = report.data.notes?.trim();
    if (note && notes < MAX_REVIEWER_NOTES) {
      notes += 1;
      const detail = redact(clip(`${plan.id}: ${note}`, NOTE_LENGTH));
      ctx.run.notes.push({ code: "reviewer-note", detail });
    }
    job.findings = report.data.findings.length;
    job.status = "done";
    await ctx.save();
  });
  return result;
}
