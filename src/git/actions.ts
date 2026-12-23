import type { GitResult, GitRun, GitStep, Pull } from "../../shared/git";
import { serialized } from "../sandbox/git";
import { redact } from "../util/redact";
import { commitFiles, selectedFiles } from "./commit";
import { gitError, mustGit, type RunOptions, run } from "./exec";
import { currentBranch, gitDirs, readGitState, selectedRemote } from "./status";
import { branchName, commitMessage, type Generate, pullText } from "./writing";

export interface OpenPullInput {
  cwd: string;
  base: string;
  title: string;
  body: string;
  draft: boolean;
}

interface ActionDeps {
  cwd: string;
  signal?: AbortSignal | undefined;
  progress(step: GitStep, line?: string): void;
  generate: Generate;
  openPull(input: OpenPullInput): Promise<{ pull: Pull; opened: boolean }>;
  sandbox?: { id: string; rename(branch: string): Promise<void> };
}

export const PUSH_TIMEOUT = 5 * 60_000;

async function newBranchName(cwd: string, message: string, remote?: string, options?: RunOptions) {
  const [refs, live] = await Promise.all([
    mustGit(cwd, ["for-each-ref", "--format=%(refname)", "refs/heads", "refs/remotes"], options),
    remote
      ? run("git", cwd, ["ls-remote", "--heads", "--", remote], { ...options, timeoutMs: 10_000 })
      : undefined,
  ]);
  const existing = new Set<string>();
  for (const ref of refs.split("\n")) {
    if (ref.startsWith("refs/heads/")) existing.add(ref.slice("refs/heads/".length));
    if (ref.startsWith("refs/remotes/")) {
      const branch = ref.slice("refs/remotes/".length);
      existing.add(branch.slice(branch.indexOf("/") + 1));
    }
  }
  if (live?.ok) {
    for (const line of live.stdout.split("\n")) {
      const ref = line.split("\t")[1];
      if (ref?.startsWith("refs/heads/")) existing.add(ref.slice("refs/heads/".length));
    }
  }
  return branchName(message, existing);
}

function pushRejected(stdout: string) {
  return stdout.split("\n").some((line) => {
    const [flag, , summary] = line.split("\t");
    return (
      flag === "!" &&
      (summary === "[rejected] (non-fast-forward)" || summary === "[rejected] (fetch first)")
    );
  });
}

async function update(cwd: string, remote: string | undefined, options: RunOptions) {
  if (!remote) throw new Error("There is no remote to update from.");
  await mustGit(cwd, ["fetch", "--", remote], options);
  const ancestor = await run(
    "git",
    cwd,
    ["merge-base", "--is-ancestor", "HEAD", "@{upstream}"],
    options,
  );
  if (ancestor.code === 1) {
    const behind = await run(
      "git",
      cwd,
      ["merge-base", "--is-ancestor", "@{upstream}", "HEAD"],
      options,
    );
    if (behind.code === 1) {
      throw new Error("Your branch and the remote have both moved. Ask Flecten to combine them.");
    }
  }
  await mustGit(cwd, ["merge", "--ff-only", "@{upstream}"], options);
}

export async function runGitAction(request: GitRun, deps: ActionDeps): Promise<GitResult> {
  const { signal, generate, progress, sandbox } = deps;
  const options: RunOptions = { signal };
  const dirs = await gitDirs(deps.cwd, options);
  return serialized(dirs?.common ?? deps.cwd, async () => {
    signal?.throwIfAborted();
    let branch = await currentBranch(deps.cwd, options);
    signal?.throwIfAborted();
    if (branch !== request.expectedBranch) {
      throw new Error(
        `The branch changed to ${redact(branch ?? "detached HEAD")}. Check the changes and try again.`,
      );
    }

    const { action, paths, newBranch, draft } = request;
    const done: string[] = [];
    const unwritten: NonNullable<GitResult["unwritten"]> = [];
    let step = "";
    let commit: GitResult["commit"];
    let createdBranch: string | undefined;
    let pushed = false;
    let pull: Pull | undefined;
    let opened = false;
    try {
      if (action === "init") {
        await mustGit(deps.cwd, ["init"], options);
        done.push("Initialized git repository.");
      } else {
        const initial = await readGitState(deps.cwd, options);
        const { status, top: cwd, remote } = initial;
        if (!cwd) throw new Error("This folder is not a git repository.");
        const wantsPull = action === "open_pull" || action === "commit_push_pull";
        const wantsCommit =
          action === "commit" || action === "commit_push" || action === "commit_push_pull";
        const wantsPush = action === "push" || action === "commit_push" || wantsPull;
        const base = status.defaultBranch;
        if (wantsPull && !newBranch && branch === base) {
          throw new Error("A pull request needs its own branch.");
        }
        if (wantsPull && !base) throw new Error("The default branch could not be found.");

        if (action === "update") {
          if (!initial.upstream) throw new Error("There is no upstream branch to update from.");
          step = "Update";
          await update(cwd, initial.upstream.remote, { ...options, timeoutMs: PUSH_TIMEOUT });
          done.push("Updated branch.");
        } else {
          if (wantsCommit && initial.incomplete && !paths) {
            throw new Error("There are too many changes. Select files to commit and try again.");
          }
          const files = wantsCommit
            ? selectedFiles({ files: initial.files, ...(paths ? { paths } : {}) })
            : [];
          const finishesOperation =
            status.operation === "merge" ||
            status.operation === "cherry-pick" ||
            status.operation === "revert";
          const shouldCommit = wantsCommit && (files.length > 0 || finishesOperation || !newBranch);
          let message = request.message?.trim();
          let filledIn = false;
          const writeMessage = async () => {
            const text = await commitMessage({ cwd, branch, files, generate, signal });
            filledIn = !text.written;
            return text.message;
          };
          if (newBranch) {
            step = "Branch creation";
            progress("branch");
            const subject =
              message ||
              (shouldCommit && files.length > 0
                ? await writeMessage()
                : (await mustGit(cwd, ["log", "-1", "--format=%s", "HEAD"], options)).trimEnd());
            if (shouldCommit && files.length > 0) message = subject;
            createdBranch = await newBranchName(cwd, subject, remote, options);
            await mustGit(cwd, ["switch", "-c", createdBranch], options);
            branch = createdBranch;
            done.push(`Created branch ${redact(branch)}.`);
          }
          if (shouldCommit) {
            if (!request.message?.trim()) {
              progress("message");
              step = "Message generation";
              message ??= await writeMessage();
            }
            progress("commit");
            step = "Commit";
            commit = await commitFiles({
              cwd,
              files,
              message: message ?? "",
              ...(signal ? { signal } : {}),
              onLine: (line) => progress("commit", line),
            });
            done.push(`Committed ${commit.sha.slice(0, 7)}.`);
            if (filledIn) {
              unwritten.push("commit");
              done.push(
                "The model did not answer, so the commit message was filled in from the file list.",
              );
            }
          }
          if (wantsPush) {
            step = "Push";
            progress("push");
            if (!branch) throw new Error("Switch to a branch before pushing.");
            const { remote, upstream } = newBranch
              ? await selectedRemote(cwd, branch, options)
              : initial;
            // A branch cut from origin/main tracks main; its own commits belong on a branch of its own name.
            const inherited = branch !== base && upstream?.merge === `refs/heads/${base}`;
            const tracking = { remote, upstream: inherited ? undefined : upstream };
            const target = tracking.upstream?.remote ?? tracking.remote;
            if (!target) throw new Error("There is no remote to push to.");
            const pushOptions = {
              ...options,
              timeoutMs: PUSH_TIMEOUT,
              onLine: (line: string) => progress("push", line),
            };
            if (sandbox && branch === `flecten/${sandbox.id}` && !tracking.upstream) {
              const subject =
                commit?.subject ??
                (await mustGit(cwd, ["log", "-1", "--format=%s", "HEAD"], options));
              const renamed = await newBranchName(cwd, subject, tracking.remote, options);
              await mustGit(cwd, ["branch", "-m", renamed], options);
              branch = renamed;
              done.push(`Renamed branch to ${redact(branch)}.`);
              await sandbox.rename(branch);
            }
            const merge = tracking.upstream?.merge ?? `refs/heads/${branch}`;
            const result = await run(
              "git",
              cwd,
              [
                "push",
                "--porcelain",
                ...(tracking.upstream ? [] : ["-u"]),
                "--",
                target,
                `HEAD:${merge}`,
              ],
              pushOptions,
            );
            if (!result.ok) {
              if (pushRejected(result.stdout)) {
                throw new Error("The remote branch has newer commits. Update first, then push.");
              }
              throw gitError(result);
            }
            pushed = true;
            done.push(`Pushed ${redact(branch)}.`);
          }
          if (wantsPull && base) {
            if (!branch) throw new Error("Switch to a branch before opening a pull request.");
            step = "Pull request description";
            progress("describe");
            const remoteRef = remote ? `refs/remotes/${remote}/${base}` : undefined;
            const hasRemoteBase =
              remoteRef &&
              (await run("git", cwd, ["show-ref", "--verify", "--quiet", remoteRef], options)).ok;
            const { written, ...description } = await pullText({
              cwd,
              base,
              head: branch,
              generate,
              signal,
              baseRef: hasRemoteBase && remoteRef ? remoteRef : `refs/heads/${base}`,
            });
            signal?.throwIfAborted();
            step = "Pull request";
            progress("pull");
            ({ pull, opened } = await deps.openPull({
              cwd,
              base,
              ...description,
              draft: draft ?? false,
            }));
            if (opened) {
              done.push(`Opened pull request #${pull.number}.`);
              if (!written) {
                unwritten.push("pull");
                done.push(
                  "The model did not answer, so the pull request text was filled in from the commits.",
                );
              }
            }
          }
        }
      }
      step = "Status refresh";
      const { status } = await readGitState(deps.cwd);
      return {
        branch: status.branch,
        ...(createdBranch ? { createdBranch } : {}),
        ...(commit ? { commit } : {}),
        pushed,
        ...(pull ? { pull } : {}),
        opened,
        ...(unwritten.length ? { unwritten } : {}),
        status: {
          ...status,
          sandbox: sandbox ? { id: sandbox.id, path: deps.cwd } : null,
          access: status.remote
            ? status.remote.host === "github.com"
              ? "no_gh"
              : "other_host"
            : "no_remote",
          pull: pull ?? null,
        },
      };
    } catch (error) {
      if (done.length === 0) throw error;
      const message = error instanceof Error ? error.message : String(error);
      throw new Error(`${done.join(" ")} ${step} failed: ${message}`, { cause: error });
    }
  });
}
