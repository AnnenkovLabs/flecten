import type { ReviewNote, ReviewSkipReason } from "../../../shared/review-run";
import type { DiffStatus } from "./diff";

export interface ScopeFile {
  path: string;
  oldPath?: string | undefined;
  /** `present` marks a file reviewed as it stands, without a diff. */
  status: DiffStatus | "present";
  additions: number;
  deletions: number;
  /** Changed line ranges of the current file. Undefined when the whole file is in scope. */
  changed?: Array<[number, number]> | undefined;
  patch?: string | undefined;
}

/** A resolved target: what reviewers are asked to cover and what they are told about it. */
export interface ReviewScope {
  kind: "change" | "area";
  base?: string | undefined;
  head?: string | undefined;
  detail?: string | undefined;
  /** Files a reviewer can open, sorted by path. */
  files: ScopeFile[];
  /** Files the change removed: their patch is shown, there is nothing to open. */
  deleted: ScopeFile[];
  skipped: Array<{ path: string; reason: ReviewSkipReason }>;
  /** Commit messages or the session request. Untrusted. */
  intent: string;
  /** The project's root REVIEW.md, read from the base revision. */
  rules: string;
  notes: ReviewNote[];
}
