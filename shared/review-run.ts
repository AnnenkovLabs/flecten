import { z } from "zod";
import {
  ReviewLensSchema,
  type ReviewMode,
  ReviewModelSchema,
  ReviewModeSchema,
  type ReviewPresetKind,
  ReviewSeveritySchema,
  type ReviewTarget,
  ReviewTargetSchema,
  ReviewTriageSchema,
} from "./review";

export const ReviewFindingSchema = z.object({
  id: z.string(),
  title: z.string(),
  severity: ReviewSeveritySchema,
  confidence: z.number(),
  file: z.string(),
  startLine: z.number(),
  endLine: z.number(),
  /** Verbatim quote, at most three lines. */
  evidence: z.string(),
  /** Problem, trigger, consequence. */
  body: z.string(),
  suggestion: z.string().optional(),
  preExisting: z.boolean(),
  /** A built-in lens id or the title of a custom lens. Empty when the reviewer did not say. */
  lens: z.string(),
  sources: z.array(z.object({ reviewer: z.string(), model: z.string() })),
  /** The quote was found in the file. */
  anchored: z.boolean(),
  /** The range touches changed lines. Always true for an area. */
  inChange: z.boolean(),
  verification: z.enum(["confirmed", "refuted", "unresolved", "duplicate", "unverified"]),
  verificationReason: z.string().optional(),
  duplicateOf: z.string().optional(),
  triage: ReviewTriageSchema,
});
export type ReviewFinding = z.infer<typeof ReviewFindingSchema>;

export const ReviewJobSchema = z.object({
  id: z.string(),
  role: z.enum(["reviewer", "verifier", "judge"]),
  /** Lens key of a specialist. Empty for a reviewer of several lenses, a verifier, the judge. */
  lens: z.string(),
  model: z.string(),
  shard: z.number().optional(),
  status: z.enum(["queued", "running", "done", "failed", "stopped"]),
  findings: z.number().optional(),
  error: z.string().optional(),
});
export type ReviewJob = z.infer<typeof ReviewJobSchema>;

export const REVIEW_SKIP_REASONS = [
  "binary",
  "generated",
  "lock",
  "vendored",
  "large",
  "deleted",
  "missing",
  "declared",
  "submodule",
  "secret",
] as const;
export type ReviewSkipReason = (typeof REVIEW_SKIP_REASONS)[number];

/** The ledger of what was and was not read. Lists are capped; the counts are exact. */
export const ReviewCoverageSchema = z.object({
  total: z.number(),
  reviewed: z.number(),
  unreviewed: z.array(z.string()),
  unreviewedCount: z.number(),
  skipped: z.array(
    z.object({
      path: z.string(),
      reason: z.enum(REVIEW_SKIP_REASONS),
      detail: z.string().optional(),
    }),
  ),
  skippedCount: z.number(),
});
export type ReviewCoverage = z.infer<typeof ReviewCoverageSchema>;

export const REVIEW_NOTE_CODES = [
  "diff-truncated",
  "files-capped",
  "dirty-overlap",
  "rules",
  "reviewer-failed",
  "verifier-failed",
  "judge-failed",
  "dropped",
  "verify-capped",
  "interrupted",
  "reviewer-note",
  "list-limited",
  "outside-folder",
] as const;
export const ReviewNoteSchema = z.object({
  code: z.enum(REVIEW_NOTE_CODES),
  detail: z.string().optional(),
});
export type ReviewNote = z.infer<typeof ReviewNoteSchema>;

export const ReviewVerdictSchema = z.enum(["blocking", "attention", "minor", "clean"]);
export type ReviewVerdict = z.infer<typeof ReviewVerdictSchema>;

export const ReviewScopeInfoSchema = z.object({
  kind: z.enum(["change", "area"]),
  /** Short revision of the base, when the target is a change. */
  base: z.string().optional(),
  /** Short revision of the head. Absent when the change ends at the working tree. */
  head: z.string().optional(),
  /** The upstream, the default branch, the release tag or the commit subject. */
  detail: z.string().optional(),
  files: z.number(),
  additions: z.number(),
  deletions: z.number(),
});
export type ReviewScopeInfo = z.infer<typeof ReviewScopeInfoSchema>;

export const ReviewRunSchema = z.object({
  id: z.string(),
  createdAt: z.string(),
  finishedAt: z.string().optional(),
  status: z.enum(["running", "done", "stopped", "failed"]),
  stage: z.enum(["scope", "review", "verify", "summary", "done"]),
  target: ReviewTargetSchema,
  lenses: z.array(ReviewLensSchema),
  mode: ReviewModeSchema,
  models: z.array(ReviewModelSchema),
  note: z.string().optional(),
  language: z.string().optional(),
  /** How many times this target was reviewed, this run included. */
  round: z.number(),
  scope: ReviewScopeInfoSchema.optional(),
  jobs: z.array(ReviewJobSchema),
  findings: z.array(ReviewFindingSchema),
  coverage: ReviewCoverageSchema,
  notes: z.array(ReviewNoteSchema),
  score: z.number().optional(),
  verdict: ReviewVerdictSchema.optional(),
  /** A reviewer failed or files were left unread: the run can never be called clean. */
  incomplete: z.boolean(),
  summary: z.string().optional(),
  usage: z.object({ input: z.number(), output: z.number(), cost: z.number().optional() }),
  error: z.string().optional(),
});
export type ReviewRun = z.infer<typeof ReviewRunSchema>;

/** One line of the review history. */
export interface ReviewRunRef {
  id: string;
  createdAt: string;
  status: ReviewRun["status"];
  mode: ReviewMode;
  target: ReviewTarget;
  round: number;
  /** Findings and open questions that are still standing. */
  findings: number;
  score?: number | undefined;
  verdict?: ReviewVerdict | undefined;
  incomplete: boolean;
}

export type ReviewPresetIssue =
  | "no-git"
  | "no-commits"
  | "no-upstream"
  | "no-default-branch"
  | "on-default-branch"
  | "no-release-tag"
  | "empty"
  | "git-failed"
  | "shallow";

export interface ReviewPreset {
  kind: ReviewPresetKind;
  /** Why the preset cannot be started. Absent when it can. */
  issue?: ReviewPresetIssue | undefined;
  files: number;
  additions: number;
  deletions: number;
  commits?: number | undefined;
  /** The upstream, the default branch, the release tag or the commit subject. */
  detail?: string | undefined;
}

export interface ReviewSessionRef {
  id: string;
  title: string;
  updatedAt: string;
  /** Files the session wrote that still exist. */
  files: number;
}

export interface ReviewOverview {
  git: boolean;
  branch?: string | undefined;
  presets: ReviewPreset[];
  sessions: ReviewSessionRef[];
  projectFiles: number;
  /** The project has a root REVIEW.md that reviewers will follow. */
  rules: boolean;
  /** Git's own words when it refused this repository or failed on it. */
  gitError?: string | undefined;
  /** Findings the user marked as intended; reviews of this project do not raise them. */
  dismissals: { file: string; title: string }[];
  activeRunId?: string | undefined;
}

export const ReviewSuggestionsSchema = z.object({
  status: z.enum(["running", "ready", "failed"]),
  generatedAt: z.string().optional(),
  areas: z.array(
    z.object({
      title: z.string(),
      paths: z.array(z.string()),
      reason: z.string(),
      files: z.number(),
    }),
  ),
  lenses: z.array(z.object({ title: z.string(), instructions: z.string() })),
  sessions: z.array(
    z.object({
      sessionId: z.string(),
      title: z.string(),
      files: z.number(),
      verify: z.string(),
    }),
  ),
  error: z.string().optional(),
});
export type ReviewSuggestions = z.infer<typeof ReviewSuggestionsSchema>;
