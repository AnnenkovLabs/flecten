import type { GitAction, GitHubAccess, GitResult, GitStatus } from "../../../../shared/git";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import { type NextStep, onDefaultBranch } from "./next-step";
import type { GitRunning, GitStore } from "./store.svelte";

export type CommitOutcome = "commit" | "commit_push" | "commit_push_pull";
export type BlockedReason = Extract<NextStep, { kind: "blocked" }>["reason"];

/** What the commit window keeps while it is closed, so a failed commit loses nothing. */
export interface CommitDraft {
  cwd: string;
  message: string;
  /** Paths the person unchecked. */
  excluded: string[];
  outcome: CommitOutcome;
  newBranch: boolean;
  asDraft: boolean;
}

export function accessReason(access: GitHubAccess): string | null {
  switch (access) {
    case "ready":
      return null;
    case "no_remote":
      return t("This repository has no remote yet");
    case "other_host":
      return t("Pull requests work with repositories on GitHub");
    case "no_gh":
    case "signed_out":
      return t("Install GitHub CLI and run gh auth login to work with pull requests");
  }
}

/** Why the checkout cannot take any step until it is sorted out. */
function stuck(status: GitStatus): string | null {
  if (status.files.some((file) => file.state === "conflicted"))
    return t("Resolve the conflicts first");
  if (status.operation === "rebase") return t("Finish the rebase first");
  if (status.branch === null) return t("Switch to a branch first");
  return null;
}

const behindReason = () => t("Update first, the remote has newer commits");

export function commitReason(status: GitStatus): string | null {
  return stuck(status) ?? (status.files.length ? null : t("Nothing has changed"));
}

export function pushReason(status: GitStatus): string | null {
  if (!status.hasRemote) return t("This repository has no remote yet");
  const reason = stuck(status);
  if (reason) return reason;
  if (status.behind > 0) return behindReason();
  return status.ahead ? null : t("Nothing to push");
}

export function updateReason(status: GitStatus): string | null {
  if (!status.hasRemote) return t("This repository has no remote yet");
  return stuck(status) ?? (status.behind ? null : t("Already up to date"));
}

export function createPullReason(status: GitStatus): string | null {
  const reason = accessReason(status.access) ?? stuck(status);
  if (reason) return reason;
  if (status.behind > 0) return behindReason();
  const commits = onDefaultBranch(status) ? status.ahead : status.aheadOfDefault;
  return status.files.length || commits ? null : t("No new commits for a pull request");
}

export function outcomeReason(
  status: GitStatus,
  outcome: CommitOutcome,
  newBranch: boolean,
): string | null {
  if (outcome === "commit") return null;
  if (outcome === "commit_push_pull") {
    const reason = accessReason(status.access);
    if (reason) return reason;
  }
  if (!status.hasRemote) return t("This repository has no remote yet");
  if (newBranch) return null;
  if (status.behind > 0) return behindReason();
  if (outcome === "commit_push_pull" && status.pull?.state === "open")
    return t("This branch already has pull request #{0}", [status.pull.number]);
  return null;
}

export function outcomeLabel(outcome: CommitOutcome): string {
  if (outcome === "commit") return t("Commit");
  if (outcome === "commit_push") return t("Commit and push");
  return t("Commit, push and open pull request");
}

export function runningLabel(running: GitRunning): string {
  const first: Record<GitAction, string> = {
    commit: "commit",
    commit_push: "commit",
    commit_push_pull: "commit",
    push: "push",
    open_pull: "pull",
    update: "update",
    init: "init",
  };
  switch (running.step ?? first[running.action]) {
    case "branch":
      return t("Creating the branch");
    case "message":
      return t("Writing the message");
    case "commit":
      return t("Committing");
    case "push":
      return t("Pushing");
    case "update":
      return t("Updating");
    case "init":
      return t("Starting Git");
    default:
      return t("Opening the pull request");
  }
}

function summary(action: GitAction, result: GitResult): string {
  if (result.pull && (action === "open_pull" || action === "commit_push_pull"))
    return result.opened
      ? t("Opened pull request #{0}", [result.pull.number])
      : t("Pushed to pull request #{0}", [result.pull.number]);
  if (action === "init") return t("Git is set up in this folder");
  if (action === "update") return t("The branch is up to date");
  if (result.commit)
    return result.pushed
      ? t("Committed and pushed: {0}", [result.commit.subject])
      : t("Committed: {0}", [result.commit.subject]);
  return t("Pushed {0}", [result.branch ?? ""]);
}

/** Runs one action and says how it went. */
export async function runGit(
  git: GitStore,
  input: Parameters<GitStore["run"]>[0],
): Promise<GitResult | null> {
  if (git.running) return null;
  const result = await git.run(input);
  if (!result) {
    if (git.error) toast.error(git.error);
    return null;
  }
  const number = result.pull?.number;
  toast.show(
    summary(input.action, result),
    number
      ? { label: t("Open pull request #{0}", [number]), run: () => git.openPull(number) }
      : undefined,
  );
  for (const text of result.unwritten ?? [])
    toast.show(
      text === "commit"
        ? t("The model did not answer, so the commit message was filled in from the file list.")
        : t("The model did not answer, so the pull request text was filled in from the commits."),
    );
  return result;
}

export function blockedText(reason: BlockedReason): string {
  switch (reason) {
    case "conflicts":
      return t("Some files have conflicts. Resolve them to continue.");
    case "operation":
      return t("A rebase is waiting to be finished.");
    case "detached":
      return t("No branch is checked out (detached HEAD).");
    case "diverged":
      return t("Your branch and the remote both have new commits.");
  }
}

export function sortOutRequest(reason: BlockedReason): string {
  switch (reason) {
    case "conflicts":
      return t("Resolve the merge conflicts in this folder and tell me what you chose.");
    case "operation":
      return t("A rebase is unfinished in this folder. Finish it without losing any work.");
    case "detached":
      return t("Git is on a detached HEAD. Move me to a suitable branch without losing commits.");
    case "diverged":
      return t(
        "My branch and the remote have diverged. Bring them together without losing commits.",
      );
  }
}

export function fixRequest(error: string): string {
  const fence = error.includes("```") ? "````" : "```";
  return `${t("A Git step failed. Find the cause and fix it.")}\n\n${fence}\n${error}\n${fence}`;
}

function positive(text: string): number | null {
  const number = Number(text);
  return Number.isSafeInteger(number) && number > 0 && String(number) === text ? number : null;
}

/**
 * Reads `42`, `#42` or a pull request address. "other" is an address of a repository that is not
 * one of `repos`; null means the text is a search.
 */
export function parsePull(input: string, repos: readonly string[]): number | "other" | null {
  const text = input.trim();
  const plain = positive(text.startsWith("#") ? text.slice(1) : text);
  if (plain) return plain;
  if (!URL.canParse(text)) return null;
  const [owner, name, kind, id] = new URL(text).pathname.split("/").filter(Boolean);
  const number = kind === "pull" ? positive(id ?? "") : null;
  if (!number) return null;
  const repo = `${owner}/${name}`.toLowerCase();
  return !repos.length || repos.some((known) => known.toLowerCase() === repo) ? number : "other";
}
