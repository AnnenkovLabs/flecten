import type {
  BuiltinLensId,
  ReviewMode,
  ReviewPresetKind,
  ReviewSeverity,
  ReviewTarget,
  ReviewTriage,
} from "../../../../shared/review";
import type { FindingStanding } from "../../../../shared/review-findings";
import type {
  ReviewJob,
  ReviewNote,
  ReviewPresetIssue,
  ReviewRun,
  ReviewSkipReason,
  ReviewVerdict,
} from "../../../../shared/review-run";
import { i18n, t } from "../i18n.svelte";
import type { StartIssue } from "./setup";

type Key = Parameters<typeof t>[0];

const PRESETS: Record<ReviewPresetKind, Key> = {
  uncommitted: "Uncommitted changes",
  "last-commit": "Last commit",
  unpushed: "Unpushed commits",
  branch: "Current branch",
  "since-release": "Since the last release",
};

/** Short names of the presets as stops on the change rail. */
const STATIONS: Record<ReviewPresetKind, Key> = {
  uncommitted: "Not committed",
  "last-commit": "Last commit",
  unpushed: "Not pushed",
  branch: "This branch",
  "since-release": "Last release",
};

const PRESET_ISSUES: Record<ReviewPresetIssue, Key> = {
  "no-git": "Not a git repository",
  "no-commits": "No commits yet",
  "no-upstream": "No upstream branch",
  "no-default-branch": "Default branch not found",
  "on-default-branch": "You are on the default branch",
  "no-release-tag": "No release tags",
  empty: "No changes to review",
  "git-failed": "Git could not read the repository",
  shallow: "Shallow clone: the parent commit is missing",
};

const LENSES: Record<BuiltinLensId, Key> = {
  correctness: "Correctness",
  security: "Security",
  performance: "Performance",
  maintainability: "Maintainability",
  tests: "Tests",
  intent: "Intent",
  adversarial: "Adversarial",
  accessibility: "Accessibility",
  seo: "SEO",
  contracts: "Contracts",
};

const LENS_HINTS: Record<BuiltinLensId, Key> = {
  correctness: "Logic errors, edge cases, broken behavior",
  security: "Injections, secrets, access control, unsafe input",
  performance: "Slow paths, wasted work, memory and network cost",
  maintainability: "Complexity, duplication, unclear structure",
  tests: "Missing or weak tests for the behavior",
  intent: "Whether the code does what was asked",
  adversarial: "A challenger that tries to break the code",
  accessibility: "Keyboard, screen readers, contrast, semantics",
  seo: "Metadata, indexing, links, page structure",
  contracts: "API, schema and type changes that break callers",
};

const MODES: Record<ReviewMode, Key> = {
  single: "Single agent",
  panel: "Multi-agent",
  swarm: "Swarm",
};

const MODE_HINTS: Record<ReviewMode, Key> = {
  single: "One reviewer covers every lens. Fast and cheap.",
  panel: "A specialist per lens, then an independent verifier checks every finding.",
  swarm: "Specialists on every model, a challenger, verifiers and a judge. The most thorough.",
};

const SEVERITIES: Record<ReviewSeverity, Key> = {
  critical: "Critical severity",
  high: "High severity",
  medium: "Medium severity",
  low: "Low severity",
};

const VERDICTS: Record<ReviewVerdict, Key> = {
  blocking: "Blocking defects",
  attention: "Needs attention",
  minor: "Minor remarks",
  clean: "No defects found",
};

const RUN_STATUSES: Record<ReviewRun["status"], Key> = {
  running: "Review in progress",
  done: "Review finished",
  stopped: "Review stopped",
  failed: "Review failed",
};

const STAGES: Record<ReviewRun["stage"], Key> = {
  scope: "Resolving the scope",
  review: "Reviewers are reading the code",
  verify: "Verifying the findings",
  summary: "Writing the summary",
  done: "Review finished",
};

const SKIPS: Record<ReviewSkipReason, Key> = {
  binary: "binary file",
  generated: "generated file",
  lock: "lock file",
  vendored: "vendored code",
  large: "file too large",
  deleted: "deleted file",
  missing: "missing on disk",
  declared: "left unread by a reviewer",
  submodule: "submodule",
  secret: "file with secrets",
};

const STANDINGS: Record<FindingStanding, Key> = {
  finding: "Findings to fix",
  question: "Open questions",
  weak: "Low confidence",
  refuted: "Refuted findings",
  dismissed: "Dismissed findings",
};

const TRIAGES: Record<ReviewTriage, Key> = {
  open: "Reopen finding",
  fixing: "Being fixed",
  wrong: "Not a problem",
  intended: "Intended",
  later: "Decide later",
};

const NOTES: Record<ReviewNote["code"], Key> = {
  "diff-truncated": "The diff was cut at the size limit: some changes may be missing",
  "files-capped": "Too many files for one review: {0}",
  "dirty-overlap": "Changed after the reviewed revision: {0}",
  rules: "Reviewers follow REVIEW.md from the project root",
  "reviewer-failed": "A reviewer failed: {0}",
  "verifier-failed": "A verifier failed: {0}",
  "judge-failed": "The judge failed: {0}",
  dropped: "Dropped by automatic checks: {0}",
  "verify-capped": "Findings left unverified: {0}",
  interrupted: "The review was interrupted before it finished",
  "reviewer-note": "Reviewer note: {0}",
  "list-limited": "The project is too large: some files were not listed for this review",
  "outside-folder": "Changes outside the open folder were not reviewed: {0}",
};

const START_ISSUES: Record<StartIssue, Key> = {
  range: "Enter a commit or a range",
  brief: "Describe what to review",
  scope: "Choose what to review",
  session: "Choose an agent session",
  preset: "This target is not available",
  running: "A review is already running",
};

const TIME: Intl.DateTimeFormatOptions = { dateStyle: "medium", timeStyle: "short" };

export function presetLabel(kind: ReviewPresetKind): string {
  return t(PRESETS[kind]);
}

/** A preset as a stop on the change rail. The release stop names the tag it starts from. */
export function stationLabel(kind: ReviewPresetKind, detail?: string): string {
  return kind === "since-release" && detail ? detail : t(STATIONS[kind]);
}

export function presetIssueLabel(issue: ReviewPresetIssue): string {
  return t(PRESET_ISSUES[issue]);
}

export function lensLabel(id: BuiltinLensId): string {
  return t(LENSES[id]);
}

export function lensHint(id: BuiltinLensId): string {
  return t(LENS_HINTS[id]);
}

/** A lens as jobs and findings name it: a built-in id or the title of a custom lens. */
export function lensName(lens: string): string {
  return Object.hasOwn(LENSES, lens) ? t(LENSES[lens as BuiltinLensId]) : lens;
}

export function modeLabel(mode: ReviewMode): string {
  return t(MODES[mode]);
}

export function modeHint(mode: ReviewMode): string {
  return t(MODE_HINTS[mode]);
}

export function severityLabel(severity: ReviewSeverity): string {
  return t(SEVERITIES[severity]);
}

export function verdictLabel(verdict: ReviewVerdict): string {
  return t(VERDICTS[verdict]);
}

export function statusLabel(status: ReviewRun["status"]): string {
  return t(RUN_STATUSES[status]);
}

export function stageLabel(stage: ReviewRun["stage"]): string {
  return t(STAGES[stage]);
}

/** What a job is busy with: its lens for a reviewer, its duty for the others. */
export function jobLabel(job: ReviewJob): string {
  if (job.role === "verifier") return t("Finding verification");
  if (job.role === "judge") return t("Final summary");
  const lens = job.lens ? lensName(job.lens) : t("All lenses");
  return job.shard === undefined ? lens : `${lens} #${job.shard + 1}`;
}

export function skipLabel(reason: ReviewSkipReason): string {
  return t(SKIPS[reason]);
}

export function standingLabel(standing: FindingStanding): string {
  return t(STANDINGS[standing]);
}

/** The state a triage leaves a finding in. For `open` it names the action that reopens it. */
export function triageLabel(triage: ReviewTriage): string {
  return t(TRIAGES[triage]);
}

export function noteLabel(note: ReviewNote): string {
  return t(NOTES[note.code], [note.detail ?? ""]);
}

/** Why the Start button is off. A preset names its own reason. */
export function startIssueLabel(issue: StartIssue, preset?: ReviewPresetIssue): string {
  return issue === "preset" && preset ? t(PRESET_ISSUES[preset]) : t(START_ISSUES[issue]);
}

export function targetLabel(target: ReviewTarget): string {
  if (target.kind === "project") return t("Whole project");
  if (target.kind === "range") return target.to ? `${target.from} ${target.to}` : target.from;
  if (target.kind === "paths") return target.title || target.paths.join(", ");
  if (target.kind === "session") return target.title || t("Agent session");
  if (target.kind === "brief") return target.text;
  return t(PRESETS[target.kind]);
}

/** A moment in the interface language, or an empty string when the value is not a date. */
export function timeLabel(iso: string): string {
  const time = new Date(iso);
  if (Number.isNaN(time.getTime())) return "";
  return new Intl.DateTimeFormat(i18n.locale, TIME).format(time);
}
