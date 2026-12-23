import { mkdir, rm } from "node:fs/promises";
import { join } from "node:path";
import type { Code } from "../../shared/chats";
import { locateRepo } from "../sandbox/git";
import type { SandboxManager } from "../sandbox/manager";
import { applyPatch } from "../sandbox/worktree";
import { verifyBundle } from "./chat";
import { MoveError } from "./error";
import { STATE_FOLDERS } from "./folder";
import { checkSubmodules, type Folder, findRepo, head, merging, snapshot } from "./folder-state";
import { line, mustGit, tryGit } from "./git";
import { describeFile, knownCommits, refsOf } from "./pack";

const BUNDLE = "code.bundle";

async function repository(path: string, signal: AbortSignal): Promise<Folder> {
  const repo = await findRepo(path, signal);
  if (!repo) throw new MoveError("failed", `${path} is not a Git repository.`);
  return repo;
}

export interface PackCode {
  /** Folder whose files travel, uncommitted work included. */
  folder: string;
  /** Package folder, made here. */
  dir: string;
  id: string;
  /** Commits the other side has: their history stays here. */
  known?: readonly string[];
  /** Parent of the packed commit instead of HEAD; the other side must have it. */
  base?: string;
  signal: AbortSignal;
}

/**
 * The folder as it is now, as one commit in a bundle. Taken with a private index: nothing of the
 * user's repository changes. Ignored files stay.
 */
export async function packCode(input: PackCode): Promise<Code> {
  const { dir, id, base, signal } = input;
  const folder = await repository(input.folder, signal);
  if (await merging(folder))
    throw new MoveError("merge", "A merge, rebase or unresolved conflict is under way.");
  await rm(dir, { recursive: true, force: true });
  await mkdir(dir, { recursive: true, mode: 0o700 });
  const snap = await snapshot(folder, join(dir, "scratch", "index"));
  await checkSubmodules(folder, snap.indexFile);
  // shortcut: files in Git LFS travel as their pointers when they were never pushed; refuse them as
  // a move does (checkLfs in pack.ts) if chats in LFS repositories come up.
  const parent =
    base ??
    (await head(folder)) ??
    (await line(folder.git, [
      "commit-tree",
      await line(folder.git, ["mktree"], ""),
      "-m",
      "flecten: root",
    ]));
  const work = await line(folder.git, [
    "commit-tree",
    snap.work,
    "-p",
    parent,
    "-m",
    "flecten: work",
  ]);
  const ref = `${refsOf(id)}/work`;
  const known = base ? [base] : await knownCommits(folder, input.known ?? []);
  try {
    await mustGit(folder.git, ["update-ref", ref, work]);
    await mustGit(folder.git, [
      "bundle",
      "create",
      join(dir, BUNDLE),
      ref,
      ...known.map((commit) => `^${commit}`),
    ]);
  } finally {
    await tryGit(folder.git, ["update-ref", "-d", ref]);
    await rm(join(dir, "scratch"), { recursive: true, force: true });
  }
  return { id, file: await describeFile(dir, BUNDLE, signal), work };
}

/** Keeps the commit from being collected: the changes of a chat are read against it. */
export async function keepCommit(
  folder: string,
  name: string,
  commit: string,
  signal: AbortSignal,
) {
  const repo = await repository(folder, signal);
  await mustGit(repo.git, ["update-ref", `refs/flecten/chats/${name}`, commit]);
}

/** Lets the commit of `keepCommit` be collected; a folder that is gone has nothing to drop. */
export async function dropCommit(folder: string, name: string) {
  const repo = await findRepo(folder, AbortSignal.timeout(30_000));
  if (repo) await mustGit(repo.git, ["update-ref", "-d", `refs/flecten/chats/${name}`]);
}

/** Commits of the folder, newest first, for the other side to say which it has. */
export async function commitsOf(folder: string, signal: AbortSignal): Promise<string[]> {
  const repo = await repository(folder, signal);
  if (!(await head(repo))) return [];
  const listed = await mustGit(repo.git, ["rev-list", "--max-count=4000", "HEAD"]);
  return listed.split("\n").filter(Boolean);
}

/** Checks the bundle against its description and takes its objects in, without any ref. */
async function unbundle(folder: Folder, dir: string, code: Code, signal: AbortSignal) {
  const found = await describeFile(dir, BUNDLE, signal);
  if (found.bytes !== code.file.bytes || found.sha256 !== code.file.sha256)
    throw new MoveError("failed", "The code arrived damaged.");
  const file = join(dir, BUNDLE);
  await verifyBundle(folder.git, file);
  await mustGit(folder.git, ["bundle", "unbundle", file]);
}

export interface LandCode {
  /** Project folder here. */
  cwd: string;
  dir: string;
  code: Code;
  /** The chat that works in the sandbox. */
  chat: string;
  title: string;
  sandboxes: SandboxManager;
  signal: AbortSignal;
}

/** A sandbox holding the code that arrived. A repeat of the same id answers the same sandbox. */
export async function landCode(input: LandCode): Promise<{ folder: string; branch: string }> {
  const { code, chat, sandboxes, signal } = input;
  const known = await sandboxes.forSession(chat);
  if (known) return { folder: known.path, branch: known.branch };
  const folder = await repository(input.cwd, signal);
  await unbundle(folder, input.dir, code, signal);
  // A folder made for this chat has no commit yet: it gets the last commit of the other side.
  if (!(await head(folder))) {
    await mustGit(folder.git, ["update-ref", "HEAD", `${code.work}^`]);
    await mustGit(folder.git, ["reset", "--hard", "--quiet"]);
  }
  const record = await sandboxes.create({
    id: `sb_${code.id.slice("mv_".length)}`,
    owner: { kind: "chat", label: input.title, sessionId: chat },
    base: code.work,
  });
  return { folder: record.path, branch: record.branch };
}

/**
 * Empties a folder made for a chat of what landed there, so it can be removed. Anything somebody
 * committed, changed or added keeps the folder as it is.
 */
export async function unlandCode(cwd: string, work: string, signal: AbortSignal) {
  const folder = await findRepo(cwd, signal);
  if (!folder) return;
  const landed = await tryGit(folder.git, ["rev-parse", "--verify", "--quiet", `${work}^`]);
  if (!landed.ok || (await head(folder)) !== landed.stdout.trim()) return;
  const own = STATE_FOLDERS.map((name) => `:(exclude)${name}`);
  const [changed, branches] = await Promise.all([
    mustGit(folder.git, ["status", "--porcelain", "--ignored", "--", ".", ...own]),
    mustGit(folder.git, ["for-each-ref", "--format=%(refname)", "refs/heads"]),
  ]);
  if (changed || branches.trim().includes("\n")) return;
  await mustGit(folder.git, ["rm", "-r", "-q", "--ignore-unmatch", "--", "."]);
}

export type AppliedCode =
  | { applied: true; files: number }
  | { applied: false; reason: "no_changes" | "conflict"; detail?: string };

/**
 * The difference between what travelled and what came back, into the working tree of `folder` as
 * uncommitted changes, whole or not at all.
 */
export async function applyCode(input: {
  folder: string;
  dir: string;
  code: Code;
  base: string;
  signal: AbortSignal;
}): Promise<AppliedCode> {
  const { code, base, signal } = input;
  const folder = await repository(input.folder, signal);
  await unbundle(folder, input.dir, code, signal);
  const range = [base, code.work];
  const patch = await mustGit(folder.git, ["diff", "--binary", "--full-index", ...range]);
  if (!patch) return { applied: false, reason: "no_changes" };
  const names = await mustGit(folder.git, ["diff", "--name-only", "-z", "--no-renames", ...range]);
  const conflict = await applyPatch(await locateRepo(folder.top), patch);
  if (conflict !== undefined) return { applied: false, reason: "conflict", detail: conflict };
  return { applied: true, files: names.split("\0").filter(Boolean).length };
}
