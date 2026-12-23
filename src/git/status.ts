import { constants } from "node:fs";
import { access, open, realpath } from "node:fs/promises";
import { join } from "node:path";
import { type GitFile, GitFileSchema, type GitStatus } from "../../shared/git";
import { abortable } from "../util/abort";
import { gitError, mustGit, type RunOptions, repoTop, run } from "./exec";

import { parseOrigin } from "./origin";

export type LocalStatus = Omit<GitStatus, "sandbox" | "access" | "pull">;
type Ref = { remote: string; merge: string };
type Counts = Pick<GitFile, "insertions" | "deletions">;
const FILE_LIMIT = 2000;
const UNTRACKED_LIMIT = 200;
const TEXT_LIMIT = 1024 * 1024;
const INTERNAL = new Set([".flecten", ".flecten-scratch", ".liquid", ".flecten-migration"]);
const ZERO = { insertions: 0, deletions: 0 };
const HEAD_RETRY_MS = 2 * 60_000;
const defaultHeads = new Map<string, Promise<string | undefined>>();
/** Until when a remote that did not answer is not asked again: every status would wait for it. */
const unanswered = new Map<string, number>();

export async function gitDirs(cwd: string, options?: RunOptions) {
  const result = await run(
    "git",
    cwd,
    ["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir"],
    options,
  );
  const [dir, common] = result.stdout.slice(0, -1).split("\n");
  if (result.ok && dir && common) return { dir, common: await realpath(common) };
}

export async function selectedRemote(cwd: string, branch: string | null, options?: RunOptions) {
  const [names, tracking] = await Promise.all([
    mustGit(cwd, ["remote"], options),
    branch === null
      ? ""
      : mustGit(
          cwd,
          [
            "for-each-ref",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)",
            "--",
            `refs/heads/${branch}`,
          ],
          options,
        ),
  ]);
  const remotes = names.trimEnd().split("\n").filter(Boolean);
  const [remoteName, merge] = tracking.trimEnd().split("\0");
  const upstream: Ref | undefined = remoteName && merge ? { remote: remoteName, merge } : undefined;
  const remote =
    remoteName && remotes.includes(remoteName)
      ? remoteName
      : remotes.includes("origin")
        ? "origin"
        : remotes.length === 1
          ? remotes[0]
          : undefined;
  return { remote, hasRemote: remotes.length > 0, upstream };
}

function remoteDetails(name: string, value: string): LocalStatus["remote"] {
  const origin = parseOrigin(value);
  return origin && { name, ...origin };
}

export async function currentBranch(cwd: string, options?: RunOptions): Promise<string | null> {
  const ref = await run("git", cwd, ["symbolic-ref", "--quiet", "HEAD"], options);
  return ref.ok && ref.stdout.startsWith("refs/heads/")
    ? ref.stdout.trimEnd().slice("refs/heads/".length)
    : null;
}

export async function defaultBranch(
  cwd: string,
  common: string,
  remote?: string,
  options?: RunOptions,
) {
  if (remote) {
    const prefix = `refs/remotes/${remote}/`;
    const local = await run("git", cwd, ["symbolic-ref", "--quiet", `${prefix}HEAD`], options);
    if (local.ok && local.stdout.startsWith(prefix))
      return local.stdout.trimEnd().slice(prefix.length);
    if ((unanswered.get(common) ?? Number.POSITIVE_INFINITY) <= Date.now()) {
      unanswered.delete(common);
      defaultHeads.delete(common);
    }
    let lookup = defaultHeads.get(common);
    if (!lookup) {
      lookup = run("git", cwd, ["ls-remote", "--symref", "--", remote, "HEAD"], {
        timeoutMs: 10_000,
      }).then(({ ok, stdout }) => {
        const [ref, target] = stdout.split("\n", 1)[0]?.split("\t") ?? [];
        const start = "ref: refs/heads/";
        if (ok && target === "HEAD" && ref?.startsWith(start)) return ref.slice(start.length);
        unanswered.set(common, Date.now() + HEAD_RETRY_MS);
        return undefined;
      });
      defaultHeads.set(common, lookup);
    }
    const head = await abortable(lookup, options?.signal);
    if (head) return head;
  }
  const refs = await mustGit(
    cwd,
    ["for-each-ref", "--format=%(refname)", "refs/heads/main", "refs/heads/master"],
    options,
  );
  const names = refs.split("\n");
  return ["main", "master"].find((name) => names.includes(`refs/heads/${name}`)) ?? null;
}

function numstat(output: string) {
  const result = new Map<string, Counts>();
  const fields = output.split("\0");
  for (let i = 0; i < fields.length - 1; i++) {
    const field = fields[i] ?? "";
    const tab = field.indexOf("\t");
    const next = field.indexOf("\t", tab + 1);
    if (tab < 0 || next < 0) continue;
    // A rename leaves the path empty and gives the old and the new one as fields of their own.
    const renamed = next + 1 === field.length;
    if (renamed) i += 2;
    const path = renamed ? fields[i] : field.slice(next + 1);
    if (path === undefined) continue;
    result.set(path, {
      insertions: Number(field.slice(0, tab)) || 0,
      deletions: Number(field.slice(tab + 1, next)) || 0,
    });
  }
  return result;
}

async function untrackedLines(top: string, path: string): Promise<Counts> {
  try {
    const file = await open(
      join(top, path),
      constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
    );
    try {
      const info = await file.stat();
      if (!info.isFile() || info.size === 0 || info.size > TEXT_LIMIT) return ZERO;
      const buffer = Buffer.alloc(info.size + 1);
      const { bytesRead } = await file.read(buffer);
      const bytes = buffer.subarray(0, bytesRead);
      if (bytesRead > TEXT_LIMIT || bytes.includes(0)) return ZERO;
      new TextDecoder("utf-8", { fatal: true }).decode(bytes);
      let insertions = bytesRead === 0 || bytes[bytesRead - 1] === 10 ? 0 : 1;
      for (const byte of bytes) if (byte === 10) insertions++;
      return { insertions, deletions: 0 };
    } finally {
      await file.close();
    }
  } catch {
    return ZERO;
  }
}

function ignored(path: string) {
  return path.split("/").some((part) => INTERNAL.has(part));
}

function changedFiles(fields: string[]) {
  const files: Array<{
    path: string;
    original?: string;
    state: GitFile["state"];
    untracked: boolean;
  }> = [];
  for (let i = 0; i < fields.length; i++) {
    const entry = fields[i] ?? "";
    const kind = entry[0];
    if (kind !== "?" && kind !== "1" && kind !== "2" && kind !== "u") continue;
    const offset = kind === "?" ? 1 : kind === "1" ? 8 : kind === "2" ? 9 : 10;
    const fieldsInEntry = entry.split(" ", offset);
    const path = entry.slice(fieldsInEntry.join(" ").length + 1);
    const original = kind === "2" ? fields[++i] : undefined;
    if (!path || (kind === "2" && !original) || ignored(path) || (original && ignored(original)))
      continue;
    const xy = fieldsInEntry[1] ?? "";
    const state =
      kind === "u"
        ? "conflicted"
        : kind === "2"
          ? "renamed"
          : xy.includes("D")
            ? "deleted"
            : kind === "?" || xy.includes("A")
              ? "added"
              : "modified";
    files.push({ path, state, untracked: kind === "?", ...(original ? { original } : {}) });
  }
  return files;
}

export async function gitOperation(dir: string): Promise<LocalStatus["operation"]> {
  const markers = [
    ["MERGE_HEAD", "merge"],
    ["rebase-merge", "rebase"],
    ["rebase-apply", "rebase"],
    ["CHERRY_PICK_HEAD", "cherry-pick"],
    ["REVERT_HEAD", "revert"],
  ] as const;
  for (const [path, type] of markers) {
    if (
      await access(join(dir, path)).then(
        () => true,
        () => false,
      )
    )
      return type;
  }
  return null;
}

async function count(cwd: string, args: string[], options?: RunOptions) {
  const out = await run("git", cwd, ["rev-list", "--count", ...args], options);
  return out.ok ? Number(out.stdout.trim()) || 0 : 0;
}

export async function readGitState(cwd: string, options?: RunOptions) {
  const status: LocalStatus = {
    repository: false,
    cwd,
    branch: null,
    defaultBranch: null,
    remote: null,
    hasRemote: false,
    hasUpstream: false,
    ahead: 0,
    behind: 0,
    aheadOfDefault: 0,
    files: [],
    truncated: false,
    ...ZERO,
    operation: null,
  };
  const top = await repoTop(cwd, options);
  const dirs = top && (await gitDirs(top, options));
  if (!top || !dirs) return { status, files: status.files };
  const output = await run(
    "git",
    top,
    [
      "status",
      "--porcelain=v2",
      "--branch",
      "--ahead-behind",
      "--renames",
      "-z",
      "--untracked-files=all",
    ],
    options,
  );
  if (!output.ok) throw gitError(output);
  const fields = output.stdout.split("\0");
  fields.pop();
  const headers = new Map(
    fields
      .filter((field) => field.startsWith("# branch."))
      .map((field) => {
        const sep = field.indexOf(" ", 2);
        return [field.slice(2, sep), field.slice(sep + 1)] as const;
      }),
  );
  const head = headers.get("branch.head");
  const branch = head && head !== "(detached)" ? head : null;
  const hasHead = headers.has("branch.oid") && headers.get("branch.oid") !== "(initial)";
  const { remote, upstream, hasRemote } = await selectedRemote(top, branch, options);
  const [base, remoteUrl, diff, pendingOperation] = await Promise.all([
    defaultBranch(top, dirs.common, remote, options),
    remote ? run("git", top, ["remote", "get-url", "--", remote], options) : undefined,
    hasHead
      ? run(
          "git",
          top,
          [
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--find-renames",
            "--numstat",
            "-z",
            "HEAD",
            "--",
          ],
          options,
        )
      : undefined,
    gitOperation(dirs.dir),
  ]);
  const [plus, minus] = headers.get("branch.ab")?.split(" ") ?? [];
  const [ahead, aheadOfDefault] = await Promise.all([
    plus
      ? Number(plus.slice(1)) || 0
      : !upstream && hasRemote && hasHead
        ? count(top, ["HEAD", "--not", "--remotes"], options)
        : 0,
    remote && base && hasHead ? count(top, [`refs/remotes/${remote}/${base}..HEAD`], options) : 0,
  ]);
  const counts = numstat(diff?.stdout ?? "");
  let untracked = 0;
  const files: GitFile[] = [];
  for (const { untracked: isUntracked, ...file } of changedFiles(fields)) {
    const stats =
      isUntracked && untracked++ < UNTRACKED_LIMIT
        ? await untrackedLines(top, file.path)
        : (counts.get(file.path) ?? ZERO);
    files.push(GitFileSchema.parse({ ...file, ...stats }));
    status.insertions += stats.insertions;
    status.deletions += stats.deletions;
  }
  Object.assign(status, {
    repository: true,
    branch,
    defaultBranch: base,
    remote: remote && remoteUrl?.ok ? remoteDetails(remote, remoteUrl.stdout) : null,
    hasRemote,
    hasUpstream: Boolean(upstream || headers.has("branch.upstream")),
    ahead,
    behind: minus ? Number(minus.slice(1)) || 0 : 0,
    aheadOfDefault,
    files: files.slice(0, FILE_LIMIT),
    truncated: output.truncated || files.length > FILE_LIMIT,
    operation: pendingOperation,
  } satisfies Partial<LocalStatus>);
  return { status, files, top, dirs, remote, upstream, incomplete: output.truncated };
}

export async function readGit(cwd: string): Promise<LocalStatus> {
  return (await readGitState(cwd)).status;
}
