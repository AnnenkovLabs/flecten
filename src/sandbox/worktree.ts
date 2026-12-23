import { appendFile, mkdir, readFile, realpath, rm } from "node:fs/promises";
import { dirname, join } from "node:path";
import { SandboxError } from "./error";
import { git, mustGit, type Repo, serialized, tail } from "./git";

export const SANDBOX_BRANCH_PREFIX = "flecten/";
/** State folders of the harness never belong in a sandbox commit. */
const EXCLUDED = [".flecten/", ".flecten-scratch/"];
const CHECKOUT_TIMEOUT_MS = 180_000;

export interface Worktree {
  path: string;
  branch: string;
  /** Commit the sandbox was cut from. */
  base: string;
}

export interface WorktreeStatus {
  /** Paths with uncommitted changes, new files included. */
  dirty: number;
  /** Commits on the sandbox branch after its base. */
  commits: number;
  /** Tracked files that differ from the base, committed or not. */
  files: number;
  insertions: number;
  deletions: number;
}

type RepoRef = Pick<Repo, "top" | "commonDir">;

export async function comparable(path: string): Promise<string> {
  const real = await realpath(path).catch(() => path);
  return process.platform === "win32" ? real.toLowerCase() : real;
}

export interface Checkout {
  path: string;
  /** Absent when its HEAD is detached. */
  branch?: string;
}

/** The main checkout first, then every worktree git knows of the repository. */
export async function listCheckouts(repo: Pick<Repo, "top">): Promise<Checkout[]> {
  // Line output: `-z` for this listing needs git 2.36, and older ones are still common.
  const listed = await git(repo.top, ["worktree", "list", "--porcelain"]);
  if (!listed.ok) return [];
  const checkouts: Checkout[] = [];
  for (const raw of listed.stdout.split("\n")) {
    const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
    if (line.startsWith("worktree ")) checkouts.push({ path: line.slice("worktree ".length) });
    const current = checkouts.at(-1);
    if (current && line.startsWith("branch refs/heads/"))
      current.branch = line.slice("branch refs/heads/".length);
  }
  return checkouts;
}

async function registered(repo: Pick<Repo, "top">, path: string): Promise<boolean> {
  const wanted = await comparable(path);
  for (const known of await listCheckouts(repo)) {
    if ((await comparable(known.path)) === wanted) return true;
  }
  return false;
}

/** Keeps harness state out of `git status` and out of sandbox commits, in every worktree. */
export async function ensureExcluded(commonDir: string): Promise<void> {
  const file = join(commonDir, "info", "exclude");
  const current = await readFile(file, "utf8").catch(() => "");
  const present = new Set(current.split("\n").map((line) => line.trim()));
  const missing = EXCLUDED.filter((entry) => !present.has(entry));
  if (missing.length === 0) return;
  await mkdir(dirname(file), { recursive: true });
  const lead = current.length > 0 && !current.endsWith("\n") ? "\n" : "";
  await appendFile(file, `${lead}${missing.join("\n")}\n`);
}

async function resolveBase(repo: Repo, base: string | undefined): Promise<string> {
  if (base === undefined) return repo.head;
  const resolved = base.startsWith("-")
    ? undefined
    : await git(repo.top, ["rev-parse", "--verify", "--quiet", `${base}^{commit}`]);
  if (!resolved?.ok) {
    throw new SandboxError("git_failed", `The sandbox base "${base}" is not a commit.`);
  }
  return resolved.stdout.trim();
}

/**
 * Cuts a worktree on its own branch from a fixed commit. Uncommitted work of the checkout is
 * never carried over: a sandbox starts from what git has.
 */
export function createWorktree(
  repo: Repo,
  input: {
    id: string;
    root: string;
    base?: string;
    /** Instead of a new `flecten/<id>`; an existing one is moved to the base first. */
    branch?: string;
    /** `-c` settings of git for the checkout. */
    config?: readonly string[];
  },
): Promise<Worktree & { existed: boolean }> {
  return serialized(repo.commonDir, async () => {
    const base = await resolveBase(repo, input.base);
    const path = join(input.root, input.id);
    const branch = input.branch ?? `${SANDBOX_BRANCH_PREFIX}${input.id}`;
    const ref = `refs/heads/${branch}`;
    const existed = (await git(repo.top, ["show-ref", "--verify", "--quiet", ref])).ok;
    await ensureExcluded(repo.commonDir);
    await mkdir(input.root, { recursive: true });
    if (existed) await mustGit(repo.top, ["update-ref", ref, base]);
    const target = existed ? [path, branch] : ["-b", branch, path, base];
    const added = await git(repo.top, [...(input.config ?? []), "worktree", "add", ...target], {
      timeoutMs: CHECKOUT_TIMEOUT_MS,
    });
    // A failing post-checkout hook exits non-zero after git has registered the tree.
    if (!added.ok && !(await registered(repo, path))) {
      throw new SandboxError("git_failed", `git worktree add failed: ${tail(added.stderr)}`);
    }
    return { path, branch, base, existed };
  });
}

function countStatusEntries(raw: string): number {
  const fields = raw.split("\0");
  let count = 0;
  for (let index = 0; index < fields.length; index += 1) {
    const entry = fields[index] ?? "";
    if (entry.length < 4) continue;
    count += 1;
    // A rename or a copy carries its source path in the next field.
    if (entry[0] === "R" || entry[0] === "C") index += 1;
  }
  return count;
}

function sumNumstat(raw: string): Pick<WorktreeStatus, "files" | "insertions" | "deletions"> {
  const fields = raw.split("\0");
  let files = 0;
  let insertions = 0;
  let deletions = 0;
  for (let index = 0; index < fields.length; index += 1) {
    const parts = (fields[index] ?? "").split("\t");
    if (parts.length < 3) continue;
    files += 1;
    // Binary files print "-" for both counts.
    insertions += Number.parseInt(parts[0] ?? "", 10) || 0;
    deletions += Number.parseInt(parts[1] ?? "", 10) || 0;
    // A rename prints an empty path here and its two paths in the next fields.
    if ((parts[2] ?? "").length === 0) index += 2;
  }
  return { files, insertions, deletions };
}

/** What the sandbox holds that its base does not. */
export async function worktreeStatus(tree: Worktree): Promise<WorktreeStatus> {
  const [status, ahead, stat] = await Promise.all([
    mustGit(tree.path, ["status", "--porcelain=v1", "-z", "--untracked-files=all"]),
    mustGit(tree.path, ["rev-list", "--count", `${tree.base}..HEAD`]),
    mustGit(tree.path, ["diff", "--numstat", "-z", tree.base]),
  ]);
  return {
    dirty: countStatusEntries(status),
    commits: Number.parseInt(ahead.trim(), 10) || 0,
    ...sumNumstat(stat),
  };
}

const LISTED = 50;

/** The work that exists only in the sandbox, as lines a person can read. */
export async function describeWork(tree: Worktree): Promise<string> {
  const [status, log] = await Promise.all([
    mustGit(tree.path, ["status", "--porcelain=v1", "--untracked-files=all"]),
    mustGit(tree.path, ["log", "--oneline", "--no-decorate", `${tree.base}..HEAD`]),
  ]);
  const section = (title: string, raw: string) => {
    const lines = raw.split("\n").filter((line) => line.length > 0);
    if (lines.length === 0) return [];
    const more = lines.length > LISTED ? [`- and ${lines.length - LISTED} more`] : [];
    return [title, ...lines.slice(0, LISTED).map((line) => `- ${line}`), ...more];
  };
  return [...section("Changed files:", status), ...section("Unmerged commits:", log)].join("\n");
}

/** Commits everything in the sandbox on its branch. False when there was nothing to commit. */
export async function commitWorktree(tree: Worktree, message: string): Promise<boolean> {
  await mustGit(tree.path, ["add", "--all"]);
  const staged = await git(tree.path, ["diff", "--cached", "--quiet"]);
  if (staged.ok) return false;
  const email = await git(tree.path, ["config", "--get", "user.email"]);
  const identity =
    email.stdout.trim().length > 0
      ? []
      : ["-c", "user.name=Flecten", "-c", "user.email=flecten@localhost"];
  // Hooks of the checkout expect its dependencies and signing would prompt: neither fits here.
  await mustGit(tree.path, [
    ...identity,
    "-c",
    "commit.gpgsign=false",
    "commit",
    "--no-verify",
    "--quiet",
    "-m",
    message,
  ]);
  return true;
}

/** Every committed change of the sandbox as one patch against its base. */
export function sandboxPatch(tree: Worktree): Promise<string> {
  return mustGit(tree.path, ["diff", "--binary", "--full-index", tree.base, "HEAD"]);
}

/** True when the sandbox branch is already part of what the checkout is on. */
export async function mergedInto(repo: Pick<Repo, "top">, tree: Worktree): Promise<boolean> {
  const merged = await git(repo.top, ["merge-base", "--is-ancestor", tree.branch, "HEAD"]);
  return merged.ok;
}

/**
 * Applies a patch to the working tree of the checkout, whole or not at all. A patch that
 * does not fit leaves every file as it was; the answer is then what git said.
 */
export function applyPatch(repo: RepoRef, patch: string): Promise<string | undefined> {
  return serialized(repo.commonDir, async () => {
    const check = await git(repo.top, ["apply", "--check", "--whitespace=nowarn", "-"], {
      input: patch,
    });
    if (!check.ok) return tail(check.stderr) || "the patch does not apply";
    await mustGit(repo.top, ["apply", "--whitespace=nowarn", "-"], { input: patch });
    return undefined;
  });
}

/**
 * Removes the worktree, and its branch unless the caller keeps it. The caller has decided
 * that the work may go.
 */
export function removeWorktree(repo: RepoRef, tree: Worktree, keepBranch = false): Promise<void> {
  return serialized(repo.commonDir, async () => {
    if (await registered(repo, tree.path)) {
      const removed = await git(repo.top, ["worktree", "remove", "--force", tree.path]);
      if (!removed.ok) {
        throw new SandboxError("git_failed", `git worktree remove failed: ${tail(removed.stderr)}`);
      }
    }
    // Ignored leftovers, such as harness state, are not git's to delete.
    await rm(tree.path, { recursive: true, force: true });
    await git(repo.top, ["worktree", "prune"]);
    if (!keepBranch) await git(repo.top, ["branch", "-D", tree.branch]);
  });
}
