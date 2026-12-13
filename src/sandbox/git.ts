import { gitBaseEnvironment, runGit } from "../store/checkpoints/shadow-git";
import { SandboxError } from "./error";

const GIT_TIMEOUT_MS = 30_000;
const MAX_OUTPUT_BYTES = 16 * 1024 * 1024;
const STDERR_TAIL = 600;

export interface GitResult {
  ok: boolean;
  code: number;
  stdout: string;
  stderr: string;
}

export interface GitOptions {
  input?: string;
  timeoutMs?: number;
}

/** The repository a sandbox is cut from. */
export interface Repo {
  /** Top folder of the checkout the project lives in. */
  top: string;
  /** Git directory shared by every worktree of the repository. */
  commonDir: string;
  /** Commit the checkout is on. */
  head: string;
}

/**
 * Runs git outside the caller's environment: it never prompts and takes no optional locks,
 * so a status in one worktree does not fight a commit in another.
 */
export async function git(
  cwd: string,
  args: readonly string[],
  options: GitOptions = {},
): Promise<GitResult> {
  try {
    const out = await runGit(
      "git",
      args,
      cwd,
      { ...gitBaseEnvironment(), GIT_TERMINAL_PROMPT: "0", GIT_OPTIONAL_LOCKS: "0" },
      {
        deadline: Date.now() + (options.timeoutMs ?? GIT_TIMEOUT_MS),
        maxOutputBytes: MAX_OUTPUT_BYTES,
        ...(options.input === undefined ? {} : { input: options.input }),
      },
    );
    const stderr = out.timedOut
      ? "git timed out"
      : out.truncated
        ? "git printed more than a sandbox reads"
        : out.stderr;
    return {
      ok: out.code === 0 && !out.timedOut && !out.truncated,
      code: out.code,
      stdout: out.stdout.toString("utf8"),
      stderr,
    };
  } catch (error) {
    return {
      ok: false,
      code: 127,
      stdout: "",
      stderr: error instanceof Error ? error.message : String(error),
    };
  }
}

/** The end of what git said, short enough for a message. */
export function tail(text: string): string {
  const trimmed = text.trim();
  return trimmed.length <= STDERR_TAIL ? trimmed : trimmed.slice(-STDERR_TAIL);
}

/** Runs git and returns its output, or fails with what git said. */
export async function mustGit(
  cwd: string,
  args: readonly string[],
  options: GitOptions = {},
): Promise<string> {
  const result = await git(cwd, args, options);
  if (!result.ok) {
    const reason = tail(result.stderr) || `exit code ${result.code}`;
    throw new SandboxError("git_failed", `git ${args[0] ?? ""} failed: ${reason}`);
  }
  return result.stdout;
}

/** Fields of a NUL-separated git listing. */
export function nulFields(text: string): string[] {
  return text.split("\0").filter((field) => field.length > 0);
}

function lines(text: string): string[] {
  return text
    .split("\n")
    .map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line))
    .filter((line) => line.length > 0);
}

/** Finds the repository of a folder and the commit it is on. */
export async function locateRepo(cwd: string): Promise<Repo> {
  const located = await git(cwd, [
    "rev-parse",
    "--path-format=absolute",
    "--show-toplevel",
    "--git-common-dir",
  ]);
  const [top, commonDir] = lines(located.stdout);
  if (!located.ok || !top || !commonDir) {
    throw new SandboxError(
      "not_a_repository",
      "A sandbox is a git worktree: this folder is not inside a git repository.",
    );
  }
  const head = await git(top, ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]);
  if (!head.ok) {
    throw new SandboxError(
      "no_commits",
      "A sandbox starts from a commit: this repository has none yet.",
    );
  }
  return { top, commonDir, head: head.stdout.trim() };
}

const chains = new Map<string, Promise<void>>();

/** One writer per repository: worktree and branch changes of parallel sandboxes never race. */
export function serialized<T>(key: string, task: () => Promise<T>): Promise<T> {
  const next = (chains.get(key) ?? Promise.resolve()).then(task, task);
  chains.set(
    key,
    next.then(
      () => undefined,
      () => undefined,
    ),
  );
  return next;
}
