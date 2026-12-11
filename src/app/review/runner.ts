import { readFile } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import { scoreFindings } from "../../../shared/review-findings";
import type { ReviewFinding, ReviewJob, ReviewRun } from "../../../shared/review-run";
import { redact } from "../../util/redact";
import { addUsage, type ReviewRunnerDeps, type RunContext, runAgent } from "./agents";
import { findBriefPaths } from "./brief";
import { type Candidate, checkCandidate } from "./checks";
import { mergeFindings } from "./merge";
import { modelKey, planReviewers } from "./plan";
import { judgePrompt } from "./prompt";
import { buildJudgeSystemPrompt } from "./prompts";
import { resolveReviewScope } from "./resolve";
import { type ReviewersResult, reviewerJob, runReviewers } from "./reviewers";
import { JudgeOutputSchema } from "./schemas";
import type { ReviewScope, ScopeFile } from "./scope";
import type { SessionFactsReader } from "./sessions";
import { loadDismissals, type StoredDismissal, saveReviewRun } from "./storage";
import { clip, splitLines, squash } from "./text";
import { runVerifiers } from "./verifiers";

const LISTED = 60;
const ERROR_LENGTH = 600;
const SUMMARY_LENGTH = 4000;

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function decisionKey(file: string, title: string): string {
  return `${file}|${squash(title).toLowerCase()}`;
}

function insideProject(path: string): boolean {
  return path.length > 0 && !isAbsolute(path) && !path.split("/").includes("..");
}

function lineTotals(files: readonly ScopeFile[]): { additions: number; deletions: number } {
  let additions = 0;
  let deletions = 0;
  for (const file of files) {
    additions += file.additions;
    deletions += file.deletions;
  }
  return { additions, deletions };
}

function describeScope(run: ReviewRun, scope: ReviewScope): void {
  const kept = lineTotals(scope.files);
  run.scope = {
    kind: scope.kind,
    ...(scope.base ? { base: scope.base } : {}),
    ...(scope.head ? { head: scope.head } : {}),
    ...(scope.detail ? { detail: scope.detail } : {}),
    files: scope.files.length,
    additions: kept.additions,
    deletions: kept.deletions + lineTotals(scope.deleted).deletions,
  };
  run.notes.push(...scope.notes);
  run.coverage = {
    total: scope.files.length,
    reviewed: 0,
    unreviewed: scope.files.slice(0, LISTED).map((file) => file.path),
    unreviewedCount: scope.files.length,
    skipped: scope.skipped.slice(0, LISTED),
    skippedCount: scope.skipped.length,
  };
}

/**
 * Deterministic checks of what reviewers raised: the file exists inside the project, the
 * quote is found, the range touches the change. Findings the user already marked as intended
 * are dropped, and every text is redacted before it is stored.
 */
async function checkCandidates(
  ctx: RunContext,
  candidates: readonly Candidate[],
  decisions: readonly StoredDismissal[],
): Promise<ReviewFinding[]> {
  const { scope, run } = ctx;
  const inScope = new Map(scope.files.map((file) => [file.path, file]));
  const decided = new Set(decisions.map((item) => decisionKey(item.file, item.title)));
  const texts = new Map<string, readonly string[] | undefined>();
  const linesOf = async (path: string): Promise<readonly string[] | undefined> => {
    if (!texts.has(path)) {
      const text = await readFile(join(ctx.deps.cwd, path), "utf8").catch(() => undefined);
      texts.set(path, text === undefined ? undefined : splitLines(text));
    }
    return texts.get(path);
  };
  const findings: ReviewFinding[] = [];
  let dropped = 0;
  for (const candidate of candidates) {
    const file = inScope.get(candidate.file);
    const wanted =
      insideProject(candidate.file) && !decided.has(decisionKey(candidate.file, candidate.title));
    let finding: ReviewFinding | undefined;
    if (wanted) {
      const checked = checkCandidate(`f${findings.length + 1}`, candidate, {
        lines: await linesOf(candidate.file),
        changed: scope.kind === "change" ? file?.changed : undefined,
      });
      finding = checked.finding;
    }
    if (!finding) {
      dropped += 1;
      continue;
    }
    // A finding in a file the change did not touch cannot sit on changed lines.
    if (scope.kind === "change" && !file) finding.inChange = false;
    finding.title = redact(finding.title);
    finding.body = redact(finding.body);
    finding.evidence = redact(finding.evidence);
    if (finding.suggestion) finding.suggestion = redact(finding.suggestion);
    findings.push(finding);
  }
  if (dropped > 0) run.notes.push({ code: "dropped", detail: String(dropped) });
  return findings;
}

/** Writes the ledger of what was read. Returns how many files were left unread. */
function finishCoverage(run: ReviewRun, scope: ReviewScope, stage: ReviewersResult): number {
  const unreviewed: string[] = [];
  const skipped: ReviewRun["coverage"]["skipped"] = [...scope.skipped];
  for (const file of scope.files) {
    if (stage.reviewed.has(file.path)) continue;
    const detail = stage.declared.get(file.path);
    if (detail === undefined) unreviewed.push(file.path);
    else skipped.push({ path: file.path, reason: "declared", ...(detail ? { detail } : {}) });
  }
  const unread = unreviewed.length + skipped.length - scope.skipped.length;
  run.coverage = {
    total: scope.files.length,
    reviewed: scope.files.length - unread,
    unreviewed: unreviewed.slice(0, LISTED),
    unreviewedCount: unreviewed.length,
    skipped: skipped.slice(0, LISTED),
    skippedCount: skipped.length,
  };
  return unread;
}

/** The closing summary of a swarm. The judge words what code already computed. */
async function runJudge(ctx: RunContext): Promise<void> {
  const model = ctx.run.models[0];
  if (!model) return;
  const job: ReviewJob = {
    id: "j1",
    role: "judge",
    lens: "",
    model: modelKey(model),
    status: "running",
  };
  ctx.run.stage = "summary";
  ctx.run.jobs.push(job);
  await ctx.save();
  const report = await runAgent(ctx.deps, {
    role: "judge",
    id: job.id,
    model,
    system: buildJudgeSystemPrompt(ctx.run.language),
    prompt: judgePrompt(ctx.run),
    schema: JudgeOutputSchema,
    signal: ctx.signal,
  });
  addUsage(ctx.run, report.usage);
  if (report.ok) {
    ctx.run.summary = redact(clip(report.data.summary.trim(), SUMMARY_LENGTH));
    job.status = "done";
    return;
  }
  if (ctx.signal.aborted) return;
  job.status = "failed";
  job.error = redact(clip(report.error, ERROR_LENGTH));
  ctx.run.notes.push({ code: "judge-failed", detail: job.error });
}

async function review(ctx: RunContext): Promise<void> {
  const { run, scope, signal } = ctx;
  const plans = planReviewers(run.mode, run.lenses, run.models, scope.files);
  run.jobs = plans.map(reviewerJob);
  run.stage = "review";
  await ctx.save();
  const decisions = await loadDismissals(ctx.deps.cwd);
  const known = decisions.map((item) => `${item.file}: ${item.title}`);
  const stage = await runReviewers(ctx, plans, known);
  // Reviewers of different lenses and models raise the same defect: verify it once.
  const candidates = mergeFindings(await checkCandidates(ctx, stage.candidates, decisions));
  if (run.mode !== "single" && candidates.length > 0 && !signal.aborted) {
    run.stage = "verify";
    run.findings = candidates;
    await ctx.save();
    await runVerifiers(ctx, candidates);
  }
  run.findings = mergeFindings(candidates);
  const unread = finishCoverage(run, scope, stage);
  const scored = scoreFindings(run.findings, run.mode);
  run.score = scored.score;
  run.verdict = scored.verdict;
  run.incomplete = stage.failed > 0 || unread > 0 || signal.aborted;
  if (run.mode === "swarm" && !signal.aborted) await runJudge(ctx);
}

/**
 * Runs one review from scope to summary. It never rejects: a failure ends the run as failed,
 * a stop ends it as stopped with everything verified so far kept.
 */
export async function executeReviewRun(
  deps: ReviewRunnerDeps,
  reader: SessionFactsReader,
  run: ReviewRun,
  signal: AbortSignal,
): Promise<void> {
  const save = (): Promise<void> => saveReviewRun(deps.cwd, run).catch(() => undefined);
  try {
    const findBrief = (text: string) => findBriefPaths(deps, run, text, signal);
    const scope = await resolveReviewScope(deps.cwd, run.target, reader, signal, findBrief);
    describeScope(run, scope);
    if (scope.files.length === 0 && scope.deleted.length === 0) {
      throw new Error("There is nothing to review in this target.");
    }
    await review({ deps, run, scope, signal, save });
    run.status = signal.aborted ? "stopped" : "done";
  } catch (error) {
    run.status = signal.aborted ? "stopped" : "failed";
    run.incomplete = true;
    if (!signal.aborted) run.error = redact(clip(messageOf(error), ERROR_LENGTH));
  }
  if (signal.aborted) run.notes.push({ code: "interrupted" });
  for (const job of run.jobs) {
    if (job.status === "queued" || job.status === "running") job.status = "stopped";
  }
  run.stage = "done";
  run.finishedAt = new Date().toISOString();
  await save();
}
