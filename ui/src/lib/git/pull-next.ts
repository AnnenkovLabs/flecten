import type { Pull } from "../../../../shared/git";

/** What moves a pull request forward, the first thing that stands in the way in front. */
export type PullNext =
  | "merged"
  | "closed"
  | "conflict"
  | "checks"
  | "review"
  | "behind"
  | "draft"
  | "running"
  | "approval"
  | "merge"
  | "unknown"
  | "held";

export function pullNext(pull: Pull): PullNext {
  if (pull.state !== "open") return pull.state;
  if (pull.merge === "conflicting") return "conflict";
  if (pull.checks === "failing") return "checks";
  if (pull.review === "changes_requested" || pull.unresolved > 0) return "review";
  if (pull.merge === "behind") return "behind";
  if (pull.draft) return "draft";
  if (pull.checks === "pending") return "running";
  if (pull.review === "required") return "approval";
  if (pull.merge === "clean") return "merge";
  return pull.merge === "unknown" ? "unknown" : "held";
}
