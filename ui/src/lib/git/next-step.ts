import type { GitAction, GitStatus } from "../../../../shared/git";

/** What the Git button offers: an action, a pull request to look at, or why nothing can be done. */
export type NextStep =
  | { kind: "run"; action: Exclude<GitAction, "commit" | "commit_push" | "commit_push_pull"> }
  /** Opens the commit window with this outcome chosen. */
  | { kind: "commit"; action: "commit" | "commit_push" | "commit_push_pull" }
  | { kind: "pull" }
  | { kind: "blocked"; reason: "detached" | "operation" | "conflicts" | "diverged" }
  | { kind: "none" };

export function onDefaultBranch(status: GitStatus): boolean {
  return status.branch !== null && status.branch === status.defaultBranch;
}

export function nextStep(status: GitStatus): NextStep {
  if (!status.repository) return { kind: "run", action: "init" };
  if (status.files.some((file) => file.state === "conflicted"))
    return { kind: "blocked", reason: "conflicts" };
  if (status.operation === "rebase") return { kind: "blocked", reason: "operation" };
  if (status.branch === null) return { kind: "blocked", reason: "detached" };
  const open = status.pull?.state === "open";
  const pulls = status.access === "ready" && !open && !onDefaultBranch(status);
  if (status.files.length > 0) {
    if (!status.hasRemote || status.behind > 0) return { kind: "commit", action: "commit" };
    return { kind: "commit", action: pulls ? "commit_push_pull" : "commit_push" };
  }
  if (status.ahead > 0 && status.behind > 0) return { kind: "blocked", reason: "diverged" };
  if (status.behind > 0) return { kind: "run", action: "update" };
  if (!status.hasRemote) return { kind: "none" };
  if (pulls && status.aheadOfDefault > 0 && status.pull?.state !== "merged")
    return { kind: "run", action: "open_pull" };
  if (status.ahead > 0) return { kind: "run", action: "push" };
  return status.pull ? { kind: "pull" } : { kind: "none" };
}
