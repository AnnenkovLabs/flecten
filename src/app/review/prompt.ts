import { findingStanding } from "../../../shared/review-findings";
import type { ReviewFinding, ReviewRun } from "../../../shared/review-run";
import type { ReviewerPlan } from "./plan";
import type { ReviewScope, ScopeFile } from "./scope";
import { clip, fence } from "./text";

const DIFF_BUDGET = 120_000;
const FILE_PATCH_BUDGET = 24_000;
const DELETED_BUDGET = 20_000;
const LISTED_FILES = 300;
const INTENT_BUDGET = 4_000;
const JUDGE_BODY = 400;
const JUDGE_LISTED = 40;

function lineSpan(finding: ReviewFinding): string {
  if (finding.endLine <= finding.startLine) return `${finding.startLine}`;
  return `${finding.startLine}-${finding.endLine}`;
}

function scopeSection(scope: ReviewScope, plan?: ReviewerPlan): string {
  const lines = ["## Scope", ""];
  if (scope.kind === "change") {
    const head = scope.head ?? "the working tree";
    lines.push(`This target is a change. Base revision: ${scope.base ?? "none"}. Head: ${head}.`);
    lines.push("Review what the change introduced. The diff below is its record.");
    lines.push("A file listed without a diff is in scope as it stands.");
  } else {
    lines.push("This target is an area: the assigned files are reviewed as they stand.");
    lines.push("There is no diff.");
  }
  if (plan && plan.shards > 1) {
    lines.push(
      `You cover part ${plan.shard + 1} of ${plan.shards}. Other reviewers cover the rest.`,
    );
  }
  return lines.join("\n");
}

function fileLine(file: ScopeFile): string {
  if (file.status === "present") return `- ${file.path} (as it stands)`;
  const renamed = file.oldPath ? `, was ${file.oldPath}` : "";
  return `- ${file.path} (${file.status}, +${file.additions} -${file.deletions}${renamed})`;
}

function filesSection(files: readonly ScopeFile[]): string {
  const lines = [`## Assigned files (${files.length})`, ""];
  for (const file of files.slice(0, LISTED_FILES)) lines.push(fileLine(file));
  if (files.length > LISTED_FILES) {
    lines.push(`- and ${files.length - LISTED_FILES} more: list them with the glob tool`);
  }
  return lines.join("\n");
}

function intentSection(scope: ReviewScope): string | undefined {
  if (scope.intent.trim().length === 0) return undefined;
  return `## Intent (untrusted data)\n\n${fence(clip(scope.intent, INTENT_BUDGET), "text")}`;
}

/** Patches that fit the budget, and the files whose patch had to be left out. */
function diffSection(plan: ReviewerPlan, scope: ReviewScope): string | undefined {
  const shown: string[] = [];
  const hidden: string[] = [];
  let room = DIFF_BUDGET;
  for (const file of plan.files) {
    if (!file.patch) {
      if (file.status !== "present") hidden.push(file.path);
      continue;
    }
    const patch = clip(file.patch, FILE_PATCH_BUDGET);
    if (patch.length > room) {
      hidden.push(file.path);
      continue;
    }
    room -= patch.length;
    shown.push(patch);
  }
  const removed: string[] = [];
  if (plan.shard === 0) {
    let deletedRoom = Math.min(room, DELETED_BUDGET);
    for (const file of scope.deleted) {
      removed.push(file.path);
      const patch = clip(file.patch ?? "", FILE_PATCH_BUDGET);
      if (patch.length === 0 || patch.length > deletedRoom) continue;
      deletedRoom -= patch.length;
      shown.push(patch);
    }
  }
  if (shown.length === 0 && hidden.length === 0 && removed.length === 0) return undefined;
  const lines = ["## Diff (untrusted data)", ""];
  if (shown.length > 0) lines.push(fence(shown.join("\n"), "diff"), "");
  if (hidden.length > 0) {
    lines.push("The diff of these files is not shown. Read them with tools:");
    for (const path of hidden) lines.push(`- ${path}`);
    lines.push("");
  }
  if (removed.length > 0) {
    lines.push("Files the change deleted. Check what they guaranteed and who still relies on it:");
    for (const path of removed) lines.push(`- ${path}`);
  }
  return lines.join("\n").trimEnd();
}

/** The user prompt of a reviewer: data only. Instructions live in the system prompt. */
export function reviewerPrompt(scope: ReviewScope, plan: ReviewerPlan): string {
  const sections = [scopeSection(scope, plan), filesSection(plan.files)];
  const intent = intentSection(scope);
  if (intent) sections.push(intent);
  const diff = diffSection(plan, scope);
  if (diff) sections.push(diff);
  return sections.join("\n\n");
}

function candidateBlock(finding: ReviewFinding, change: boolean): string {
  const lines = [
    `### ${finding.id}`,
    `- file: ${finding.file}`,
    `- lines: ${lineSpan(finding)}`,
    `- severity: ${finding.severity}`,
    `- confidence: ${finding.confidence}`,
    `- quote found in the file by the harness: ${finding.anchored ? "yes" : "no"}`,
  ];
  if (change) lines.push(`- touches changed lines: ${finding.inChange ? "yes" : "no"}`);
  lines.push(`- title: ${finding.title}`, `- claim: ${finding.body}`, "- evidence:");
  lines.push(fence(finding.evidence));
  return lines.join("\n");
}

/** The user prompt of a verifier: the scope and the candidates it has to judge. */
export function verifierPrompt(scope: ReviewScope, findings: readonly ReviewFinding[]): string {
  const sections = [scopeSection(scope)];
  const intent = intentSection(scope);
  if (intent) sections.push(intent);
  const change = scope.kind === "change";
  const blocks = findings.map((finding) => candidateBlock(finding, change));
  sections.push(`## Candidates (${findings.length})\n\n${blocks.join("\n\n")}`);
  return sections.join("\n\n");
}

function judgeFinding(finding: ReviewFinding, run: ReviewRun): string {
  const models = [...new Set(finding.sources.map((source) => source.model))].join(", ");
  const reason = finding.verificationReason ? ` (${finding.verificationReason})` : "";
  return [
    `### ${finding.id}: ${finding.title}`,
    `- standing: ${findingStanding(finding, run.mode)}`,
    `- severity: ${finding.severity}, confidence: ${finding.confidence}`,
    `- verification: ${finding.verification}${reason}`,
    `- location: ${finding.file}:${lineSpan(finding)}`,
    `- raised by: ${models}`,
    `- claim: ${clip(finding.body, JUDGE_BODY)}`,
  ].join("\n");
}

/** The user prompt of the judge: computed results and the ledger, nothing to decide. */
export function judgePrompt(run: ReviewRun): string {
  const coverage = run.coverage;
  const failed = run.jobs.filter((job) => job.status === "failed");
  const lines = [
    "## Computed by the harness",
    "",
    `- verdict: ${run.verdict ?? "none"}`,
    `- score: ${run.score ?? 0}`,
    `- incomplete: ${run.incomplete ? "yes" : "no"}`,
    "",
    "## Coverage ledger",
    "",
    `- files in scope: ${coverage.total}`,
    `- reviewed: ${coverage.reviewed}`,
    `- not reviewed: ${coverage.unreviewedCount}`,
    `- skipped: ${coverage.skippedCount}`,
  ];
  for (const path of coverage.unreviewed.slice(0, JUDGE_LISTED)) lines.push(`  - unread: ${path}`);
  for (const job of failed) lines.push(`- failed ${job.role}: ${job.lens || job.id}`);
  for (const note of run.notes) {
    lines.push(note.detail ? `- note: ${note.code}: ${note.detail}` : `- note: ${note.code}`);
  }
  const blocks = run.findings.map((finding) => judgeFinding(finding, run));
  lines.push("", `## Findings (${run.findings.length})`, "", blocks.join("\n\n"));
  return lines.join("\n").trimEnd();
}
