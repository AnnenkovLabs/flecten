import { existsSync } from "node:fs";
import { dirname, join, parse } from "node:path";

const GIT_TIMEOUT_MS = 1_200;
const MAX_STATUS_LINES = 15;
const MAX_LOG_LINES = 5;

function hasGitMarker(startDir: string): boolean {
  let current = startDir;
  const { root } = parse(current);
  for (let depth = 0; depth < 16; depth += 1) {
    if (existsSync(join(current, ".git"))) return true;
    if (current === root) return false;
    const parent = dirname(current);
    if (parent === current) return false;
    current = parent;
  }
  return false;
}

async function runGit(cwd: string, args: readonly string[]): Promise<string | undefined> {
  const git = Bun.which("git");
  if (!git) return undefined;
  let proc: ReturnType<typeof Bun.spawn>;
  try {
    proc = Bun.spawn({
      cmd: [git, ...args],
      cwd,
      stdout: "pipe",
      stderr: "ignore",
      env: { ...process.env, GIT_OPTIONAL_LOCKS: "0", GIT_TERMINAL_PROMPT: "0" },
    });
  } catch {
    return undefined;
  }
  const timer = setTimeout(() => {
    try {
      proc.kill("SIGKILL");
    } catch {}
  }, GIT_TIMEOUT_MS);
  try {
    if (!proc.stdout || typeof proc.stdout === "number") return undefined;
    const [text, code] = await Promise.all([new Response(proc.stdout).text(), proc.exited]);
    if (code !== 0) return undefined;
    return text.trimEnd();
  } catch {
    return undefined;
  } finally {
    clearTimeout(timer);
  }
}

export interface GitSnapshot {
  readonly branch: string;
  readonly defaultBranch?: string;
  readonly statusLines: readonly string[];
  readonly totalDirty: number;
  readonly recentCommits: readonly string[];
}

const MAX_REMEMBERED = 64;
const lastSnapshots = new Map<string, GitSnapshot | undefined>();

/**
 * The git state of a workspace. With `reuse` the last snapshot is returned without running git:
 * a prompt refresh for a chat whose prompt is frozen never shows the snapshot to the model.
 */
export async function collectGitSnapshot(
  cwd: string,
  reuse = false,
): Promise<GitSnapshot | undefined> {
  if (reuse && lastSnapshots.has(cwd)) return lastSnapshots.get(cwd);
  const snapshot = await readGitSnapshot(cwd);
  if (lastSnapshots.size >= MAX_REMEMBERED) lastSnapshots.clear();
  lastSnapshots.set(cwd, snapshot);
  return snapshot;
}

async function readGitSnapshot(cwd: string): Promise<GitSnapshot | undefined> {
  if (!hasGitMarker(cwd)) return undefined;
  const [branchRaw, headRef, statusRaw, logRaw] = await Promise.all([
    runGit(cwd, ["rev-parse", "--abbrev-ref", "HEAD"]),
    runGit(cwd, ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]),
    runGit(cwd, ["status", "--porcelain=v1", "--untracked-files=normal"]),
    runGit(cwd, ["log", `-n${MAX_LOG_LINES}`, "--oneline", "--no-decorate"]),
  ]);
  const branch = branchRaw?.trim();
  if (!branch) return undefined;
  const defaultBranch = headRef?.trim().startsWith("origin/")
    ? headRef.trim().slice("origin/".length)
    : undefined;
  const allStatus = statusRaw
    ? statusRaw
        .split("\n")
        .map((line) => line.replaceAll("\r", ""))
        .filter((line) => line.length > 0)
    : [];
  const recentCommits = logRaw
    ? logRaw
        .split("\n")
        .map((line) => line.trim())
        .filter((line) => line.length > 0)
        .slice(0, MAX_LOG_LINES)
    : [];
  return {
    branch,
    ...(defaultBranch ? { defaultBranch } : {}),
    statusLines: allStatus.slice(0, MAX_STATUS_LINES),
    totalDirty: allStatus.length,
    recentCommits,
  };
}

export function formatGitSnapshot(snapshot: GitSnapshot): string {
  const lines = [
    `Git branch: ${snapshot.branch}${snapshot.defaultBranch && snapshot.defaultBranch !== snapshot.branch ? ` (default: ${snapshot.defaultBranch})` : ""}`,
  ];
  if (snapshot.totalDirty === 0) {
    lines.push("Git status: clean");
  } else {
    const more =
      snapshot.totalDirty > snapshot.statusLines.length
        ? ` (+${snapshot.totalDirty - snapshot.statusLines.length} more)`
        : "";
    lines.push(`Git status (${snapshot.totalDirty} changed${more}):`);
    for (const entry of snapshot.statusLines) lines.push(`  ${entry}`);
  }
  if (snapshot.recentCommits.length > 0) {
    lines.push("Recent commits:");
    for (const commit of snapshot.recentCommits) lines.push(`  ${commit}`);
  }
  return lines.join("\n");
}
