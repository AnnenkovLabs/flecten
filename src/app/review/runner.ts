import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { ReviewModel } from "../../../shared/review";
import { scoreFindings } from "../../../shared/review-findings";
import type {
  ReviewCoverage,
  ReviewFinding,
  ReviewJob,
  ReviewRun,
  ReviewSuggestions,
} from "../../../shared/review-run";
import type { HarnessConfig } from "../../config/schema";
import type { SubagentChildRequest, SubagentChildResult } from "../../core/subagents/types";
import { checkCandidate, normalizePath } from "./checks";
import { listProjectFiles } from "./filters";
import { git } from "./git";
import { selectPaths } from "./match";
import { mergeFindings } from "./merge";
import { modelKey, planReviewers, planVerifiers } from "./plan";
import { judgePrompt, reviewerPrompt, verifierPrompt } from "./prompt";
import {
  buildJudgeSystemPrompt,
  buildReviewerSystemPrompt,
  buildSuggestSystemPrompt,
  buildVerifierSystemPrompt,
} from "./prompts";
import { type ReviewSessionLogSource, resolveReviewScope } from "./resolve";
import {
  JudgeOutputSchema,
  ReviewerOutputSchema,
  SuggestOutputSchema,
  VerifierOutputSchema,
} from "./schemas";
import { loadDismissals, saveReviewRun } from "./storage";
import { splitLines } from "./text";

export interface ReviewRunnerDeps {
  cwd: string;
  config(): HarnessConfig;
  runChild(request: SubagentChildRequest): Promise<SubagentChildResult>;
  sessions: ReviewSessionLogSource;
}

const READONLY_TOOLS = ["read", "grep", "glob", "lsp"] as const;
const READONLY_RULES = [{ action: "read" as const, policy: "allow" as const }];

function addUsage(
  run: ReviewRun,
  usage: { input: number; output: number; cost?: number | undefined },
): void {
  run.usage.input += usage.input;
  run.usage.output += usage.output;
  if (usage.cost !== undefined) run.usage.cost = (run.usage.cost ?? 0) + usage.cost;
}

function parseJson(text: string): unknown {
  const trimmed = text.trim();
  try {
    return JSON.parse(trimmed);
  } catch {
    const start = trimmed.indexOf("{");
    const end = trimmed.lastIndexOf("}");
    if (start >= 0 && end > start) return JSON.parse(trimmed.slice(start, end + 1));
    throw new Error("Malformed JSON output from review agent.");
  }
}

async function runStructuredChild(
  deps: ReviewRunnerDeps,
  id: string,
  model: ReviewModel,
  systemPrompt: string,
  userPrompt: string,
  resultSchema: import("zod").ZodType,
  signal: AbortSignal,
  maxTurns = 12,
): Promise<SubagentChildResult> {
  return deps.runChild({
    spec: {
      id,
      name: id,
      description: `Review agent ${id}`,
      systemPrompt,
      allowedTools: [...READONLY_TOOLS],
      provider: model.provider,
      model: model.model,
      permissions: READONLY_RULES,
      budget: { maxTurns, maxTokens: 8192 },
      resultSchema,
    },
    systemPrompt,
    messages: [{ role: "user", content: userPrompt }],
    allowedTools: [...READONLY_TOOLS],
    permissions: READONLY_RULES,
    budget: { maxTurns, maxTokens: 8192 },
    signal,
  });
}

export async function executeReviewRun(
  deps: ReviewRunnerDeps,
  run: ReviewRun,
  signal: AbortSignal,
): Promise<void> {
  const persist = () => saveReviewRun(deps.cwd, run).catch(() => undefined);
  try {
    const scope = await resolveReviewScope(deps.cwd, run.target, deps.sessions, signal);
    run.scope = {
      kind: scope.kind,
      ...(scope.base ? { base: scope.base } : {}),
      ...(scope.head ? { head: scope.head } : {}),
      ...(scope.detail ? { detail: scope.detail } : {}),
      files: scope.files.length,
      additions: scope.files.reduce((sum, f) => sum + f.additions, 0),
      deletions:
        scope.files.reduce((sum, f) => sum + f.deletions, 0) +
        scope.deleted.reduce((sum, f) => sum + f.deletions, 0),
    };
    run.notes.push(...scope.notes);
    run.coverage = {
      total: scope.files.length,
      reviewed: 0,
      unreviewed: scope.files.slice(0, 60).map((f) => f.path),
      unreviewedCount: scope.files.length,
      skipped: scope.skipped.slice(0, 60),
      skippedCount: scope.skipped.length,
    };
    const plans = planReviewers(run.mode, run.lenses, run.models, scope.files);
    run.jobs = plans.map(
      (plan): ReviewJob => ({
        id: plan.id,
        role: "reviewer",
        lens:
          plan.stance === "panel"
            ? plan.lenses[0]?.kind === "builtin"
              ? plan.lenses[0].id
              : (plan.lenses[0]?.title ?? "")
            : "",
        model: modelKey(plan.model),
        ...(plan.shards > 1 ? { shard: plan.shard } : {}),
        status: "queued",
      }),
    );
    run.stage = "review";
    await persist();

    const dismissals = (await loadDismissals(deps.cwd)).map((d) => `${d.file}: ${d.title}`);
    const reviewedSet = new Set<string>();
    const rawCandidates: Array<{
      candidate: import("./checks").Candidate;
      filePath: string;
    }> = [];
    let failedJobs = 0;

    await Promise.all(
      plans.map(async (plan, idx) => {
        const job = run.jobs[idx];
        if (!job) return;
        if (signal.aborted) {
          job.status = "stopped";
          return;
        }
        job.status = "running";
        await persist();
        const sys = await buildReviewerSystemPrompt(
          plan,
          scope.rules,
          dismissals,
          run.note,
          run.language,
        );
        const res = await runStructuredChild(
          deps,
          plan.id,
          plan.model,
          sys,
          reviewerPrompt(scope, plan),
          ReviewerOutputSchema,
          signal,
        );
        addUsage(run, res.usage);
        if (signal.aborted) {
          job.status = "stopped";
          return;
        }
        if (res.error) {
          job.status = "failed";
          job.error = res.error;
          failedJobs += 1;
          run.notes.push({ code: "reviewer-failed", detail: `${plan.id}: ${res.error}` });
          await persist();
          return;
        }
        try {
          const parsed = ReviewerOutputSchema.parse(parseJson(res.text));
          for (const f of parsed.reviewed) reviewedSet.add(normalizePath(f));
          const lensLabel =
            job.lens ||
            (plan.lenses[0]?.kind === "builtin"
              ? plan.lenses[0].id
              : (plan.lenses[0]?.title ?? ""));
          for (const c of parsed.findings) {
            rawCandidates.push({
              filePath: normalizePath(c.file),
              candidate: {
                ...c,
                lens: c.lens || lensLabel,
                reviewer: plan.id,
                model: modelKey(plan.model),
              },
            });
          }
          if (parsed.notes) run.notes.push({ code: "reviewer-note", detail: parsed.notes });
          job.findings = parsed.findings.length;
          job.status = "done";
        } catch (err) {
          job.status = "failed";
          job.error = err instanceof Error ? err.message : String(err);
          failedJobs += 1;
          run.notes.push({ code: "reviewer-failed", detail: `${plan.id}: ${job.error}` });
        }
        await persist();
      }),
    );

    const scopeByPath = new Map(scope.files.map((f) => [f.path, f]));
    const checked: ReviewFinding[] = [];
    let dropped = 0;
    const fileLinesCache = new Map<string, readonly string[] | undefined>();
    const readFileLines = async (rel: string): Promise<readonly string[] | undefined> => {
      if (fileLinesCache.has(rel)) return fileLinesCache.get(rel);
      try {
        const lines = splitLines(await readFile(join(deps.cwd, rel), "utf8"));
        fileLinesCache.set(rel, lines);
        return lines;
      } catch {
        fileLinesCache.set(rel, undefined);
        return undefined;
      }
    };

    for (let i = 0; i < rawCandidates.length; i += 1) {
      const entry = rawCandidates[i];
      if (!entry) continue;
      const lines = await readFileLines(entry.filePath);
      const sf = scopeByPath.get(entry.filePath);
      const outcome = checkCandidate(`f${i + 1}`, entry.candidate, {
        lines,
        changed: scope.kind === "change" ? sf?.changed : undefined,
      });
      if (outcome.finding) checked.push(outcome.finding);
      else dropped += 1;
    }
    if (dropped > 0) run.notes.push({ code: "dropped", detail: String(dropped) });

    if ((run.mode === "panel" || run.mode === "swarm") && checked.length > 0 && !signal.aborted) {
      run.stage = "verify";
      const { plans: vPlans, left } = planVerifiers(checked, run.models);
      if (left.length > 0) run.notes.push({ code: "verify-capped", detail: String(left.length) });
      const vJobs: ReviewJob[] = vPlans.map((vp) => ({
        id: vp.id,
        role: "verifier",
        lens: "",
        model: modelKey(vp.model),
        status: "queued",
      }));
      run.jobs.push(...vJobs);
      await persist();
      const vSys = await buildVerifierSystemPrompt(scope.rules, run.language);
      const byId = new Map(checked.map((f) => [f.id, f]));
      await Promise.all(
        vPlans.map(async (vp, idx) => {
          const job = vJobs[idx];
          if (!job) return;
          if (signal.aborted) {
            job.status = "stopped";
            return;
          }
          job.status = "running";
          await persist();
          const res = await runStructuredChild(
            deps,
            vp.id,
            vp.model,
            vSys,
            verifierPrompt(scope, vp.findings),
            VerifierOutputSchema,
            signal,
            8,
          );
          addUsage(run, res.usage);
          if (res.error || signal.aborted) {
            job.status = signal.aborted ? "stopped" : "failed";
            if (res.error) {
              job.error = res.error;
              failedJobs += 1;
              run.notes.push({ code: "verifier-failed", detail: `${vp.id}: ${res.error}` });
            }
            await persist();
            return;
          }
          try {
            const parsed = VerifierOutputSchema.parse(parseJson(res.text));
            for (const dec of parsed.decisions) {
              const target = byId.get(dec.id);
              if (!target) continue;
              const isRefutedWithoutQuote =
                dec.decision === "refuted" && dec.reason.trim().length < 8;
              target.verification = isRefutedWithoutQuote ? "unresolved" : dec.decision;
              target.verificationReason = dec.reason;
              if (dec.duplicateOf) target.duplicateOf = dec.duplicateOf;
              if (dec.severity) target.severity = dec.severity;
              if (dec.evidence) {
                target.file = normalizePath(dec.evidence.file);
                target.startLine = dec.evidence.startLine;
                target.endLine = dec.evidence.endLine;
                target.evidence = dec.evidence.quote;
              }
            }
            job.status = "done";
          } catch (err) {
            job.status = "failed";
            job.error = err instanceof Error ? err.message : String(err);
            failedJobs += 1;
            run.notes.push({ code: "verifier-failed", detail: `${vp.id}: ${job.error}` });
          }
          await persist();
        }),
      );
    }

    run.findings = mergeFindings(checked);
    const unreviewed = scope.files.map((f) => f.path).filter((p) => !reviewedSet.has(p));
    const coverage: ReviewCoverage = {
      total: scope.files.length,
      reviewed: scope.files.length - unreviewed.length,
      unreviewed: unreviewed.slice(0, 60),
      unreviewedCount: unreviewed.length,
      skipped: scope.skipped.slice(0, 60),
      skippedCount: scope.skipped.length,
    };
    run.coverage = coverage;
    const scored = scoreFindings(run.findings, run.mode);
    run.score = scored.score;
    run.verdict = scored.verdict;
    run.incomplete = failedJobs > 0 || coverage.unreviewedCount > 0 || signal.aborted;

    if (run.mode === "swarm" && !signal.aborted && run.models[0]) {
      run.stage = "summary";
      const jJob: ReviewJob = {
        id: "j1",
        role: "judge",
        lens: "",
        model: modelKey(run.models[0]),
        status: "running",
      };
      run.jobs.push(jJob);
      await persist();
      const jSys = await buildJudgeSystemPrompt(run.language);
      const res = await runStructuredChild(
        deps,
        "j1",
        run.models[0],
        jSys,
        judgePrompt(run),
        JudgeOutputSchema,
        signal,
        4,
      );
      addUsage(run, res.usage);
      if (res.error) {
        jJob.status = "failed";
        jJob.error = res.error;
        run.notes.push({ code: "judge-failed", detail: res.error });
      } else {
        try {
          run.summary = JudgeOutputSchema.parse(parseJson(res.text)).summary;
          jJob.status = "done";
        } catch (err) {
          jJob.status = "failed";
          jJob.error = err instanceof Error ? err.message : String(err);
          run.notes.push({ code: "judge-failed", detail: jJob.error });
        }
      }
    }

    run.stage = "done";
    run.status = signal.aborted ? "stopped" : "done";
    run.finishedAt = new Date().toISOString();
    await persist();
  } catch (err) {
    run.stage = "done";
    run.status = signal.aborted ? "stopped" : "failed";
    run.incomplete = true;
    run.error = err instanceof Error ? err.message : String(err);
    run.finishedAt = new Date().toISOString();
    await persist();
  }
}

export async function runScopeSuggestions(
  deps: ReviewRunnerDeps,
  model: ReviewModel,
  language: string | undefined,
  signal: AbortSignal,
): Promise<ReviewSuggestions> {
  const files = await listProjectFiles(deps.cwd, 400);
  const gitLog = await git(deps.cwd, ["log", "--oneline", "-n", "15"], { signal });
  const recentSessions = await deps.sessions.list({ limit: 8 }).catch(() => []);
  const _userPrompt = [
    `## Files (${files.length})`,
    files.slice(0, 150).join("\n"),
    gitLog.ok && gitLog.stdout.trim() ? `## Recent commits\n${gitLog.stdout.trim()}` : "",
    recentSessions.length > 0
      ? `## Recent sessions\n${recentSessions.map((s) => `- ${s.id}: ${s.title}`).join("\n")}`
      : "",
  ]
    .filter(Boolean)
    .join("\n\n");
  const sys = await buildSuggestSystemPrompt(language);
  const res = await runStructuredChild(
    deps,
    "suggest",
    model,
    sys,
    _userPrompt,
    SuggestOutputSchema,
    signal,
    6,
  );
  if (res.error) {
    return { status: "failed", areas: [], lenses: [], sessions: [], error: res.error };
  }
  const parsed = SuggestOutputSchema.parse(parseJson(res.text));
  const areas = parsed.areas
    .map((area) => ({
      ...area,
      files: selectPaths(area.paths, files).length,
    }))
    .filter((area) => area.files > 0)
    .slice(0, 6);
  const sessionIds = new Set(recentSessions.map((s) => s.id));
  const sessions = parsed.sessions
    .filter((s) => sessionIds.has(s.sessionId))
    .map((s) => ({ ...s, files: 1 }))
    .slice(0, 5);
  return {
    status: "ready",
    generatedAt: new Date().toISOString(),
    areas,
    lenses: parsed.lenses.slice(0, 4),
    sessions,
  };
}
