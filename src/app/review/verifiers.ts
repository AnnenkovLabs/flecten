import type { ReviewFinding, ReviewJob } from "../../../shared/review-run";
import { redact } from "../../util/redact";
import { addUsage, concurrency, type RunContext, runAgent, runPool } from "./agents";
import { normalizePath } from "./checks";
import { modelKey, planVerifiers } from "./plan";
import { verifierPrompt } from "./prompt";
import { buildVerifierSystemPrompt } from "./prompts";
import { toSeverity, toVerdict, type VerifierDecision, VerifierOutputSchema } from "./schemas";
import { clip } from "./text";

const ERROR_LENGTH = 400;
const REASON_LENGTH = 600;
const EVIDENCE_LENGTH = 600;
/** A refutation has to say what in the code contradicts the claim. */
const MIN_REFUTATION = 12;

function applyDecision(
  target: ReviewFinding,
  decision: VerifierDecision,
  known: ReadonlyMap<string, ReviewFinding>,
): void {
  const verdict = toVerdict(decision.decision);
  const reason = redact(clip(decision.reason.trim(), REASON_LENGTH));
  if (reason.length > 0) target.verificationReason = reason;
  if (verdict === "duplicate") {
    const survivor = known.get(decision.duplicateOf?.trim() ?? "");
    target.verification = survivor && survivor !== target ? "duplicate" : "unresolved";
    if (target.verification === "duplicate" && survivor) target.duplicateOf = survivor.id;
    return;
  }
  if (verdict === "refuted") {
    target.verification = reason.length >= MIN_REFUTATION ? "refuted" : "unresolved";
    return;
  }
  target.verification = verdict;
  if (verdict !== "confirmed") return;
  if (decision.severity) target.severity = toSeverity(decision.severity);
  const evidence = decision.evidence;
  // A corrected location is taken only inside the same file: it cannot be checked elsewhere.
  if (!evidence || normalizePath(evidence.file) !== target.file) return;
  const start = Math.max(1, Math.trunc(evidence.startLine));
  target.startLine = start;
  target.endLine = Math.max(start, Math.trunc(evidence.endLine ?? evidence.startLine));
  const quote = evidence.quote.trim();
  if (quote.length > 0) target.evidence = redact(clip(quote, EVIDENCE_LENGTH));
}

/**
 * Sends candidates to verifiers in batches and writes their decisions into the findings.
 * A candidate no verifier judged stays `unverified` and is shown as an open question.
 */
export async function runVerifiers(
  ctx: RunContext,
  findings: readonly ReviewFinding[],
): Promise<void> {
  const { plans, left } = planVerifiers(findings, ctx.run.models);
  if (left.length > 0) ctx.run.notes.push({ code: "verify-capped", detail: String(left.length) });
  const jobs: ReviewJob[] = plans.map((plan) => ({
    id: plan.id,
    role: "verifier",
    lens: "",
    model: modelKey(plan.model),
    status: "queued",
  }));
  ctx.run.jobs.push(...jobs);
  await ctx.save();
  const system = buildVerifierSystemPrompt(ctx.scope.rules, ctx.run.language);
  const known = new Map(findings.map((finding) => [finding.id, finding]));
  await runPool(plans, concurrency(ctx.deps), async (plan, index) => {
    const job = jobs[index];
    if (!job || ctx.signal.aborted) return;
    job.status = "running";
    await ctx.save();
    const report = await runAgent(ctx.deps, {
      role: "verifier",
      id: plan.id,
      model: plan.model,
      system,
      prompt: verifierPrompt(ctx.scope, plan.findings),
      schema: VerifierOutputSchema,
      signal: ctx.signal,
    });
    addUsage(ctx.run, report.usage);
    if (ctx.signal.aborted) return;
    if (!report.ok) {
      job.status = "failed";
      job.error = redact(clip(report.error, ERROR_LENGTH));
      ctx.run.notes.push({ code: "verifier-failed", detail: `${plan.id}: ${job.error}` });
      await ctx.save();
      return;
    }
    const batch = new Set(plan.findings.map((finding) => finding.id));
    for (const decision of report.data.decisions) {
      const target = known.get(decision.id.trim());
      if (target && batch.has(target.id)) applyDecision(target, decision, known);
    }
    job.status = "done";
    await ctx.save();
  });
}
