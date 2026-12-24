import { tail } from "../sandbox/git";
import { gitBaseEnvironment, runGit } from "../store/checkpoints/shadow-git";
import { MoveError } from "./error";

const MAX_OUTPUT_BYTES = 64 * 1024 * 1024;
/** One call never outlives this, whatever the signal of the operation allows. */
const CALL_TIMEOUT_MS = 10 * 60_000;

/** Hooks and the file system monitor of the user never run while a chat is carried. */
export const QUIET_CONFIG = [
  "-c",
  "core.hooksPath=/dev/null",
  "-c",
  "core.fsmonitor=false",
  "-c",
  "core.quotePath=false",
];

/** For `info/attributes` of a store of ours: no conversion of any file. */
export const RAW_ATTRIBUTES = "* -text -filter -eol -ident -working-tree-encoding\n";

export interface Git {
  cwd: string;
  env: Record<string, string>;
  signal: AbortSignal;
}

export function gitIn(cwd: string, signal: AbortSignal, env: Record<string, string> = {}): Git {
  return {
    cwd,
    signal,
    env: {
      ...gitBaseEnvironment(),
      GIT_TERMINAL_PROMPT: "0",
      GIT_OPTIONAL_LOCKS: "0",
      GIT_LFS_SKIP_SMUDGE: "1",
      GIT_AUTHOR_NAME: "Flecten",
      GIT_AUTHOR_EMAIL: "flecten@localhost",
      GIT_COMMITTER_NAME: "Flecten",
      GIT_COMMITTER_EMAIL: "flecten@localhost",
      ...env,
    },
  };
}

export const withEnv = (git: Git, env: Record<string, string>): Git => ({
  ...git,
  env: { ...git.env, ...env },
});

export async function tryGit(git: Git, args: readonly string[], input?: string) {
  git.signal.throwIfAborted();
  const out = await runGit("git", [...QUIET_CONFIG, ...args], git.cwd, git.env, {
    deadline: Date.now() + CALL_TIMEOUT_MS,
    maxOutputBytes: MAX_OUTPUT_BYTES,
    ...(input === undefined ? {} : { input }),
  }).catch((error: NodeJS.ErrnoException) => {
    // A missing folder also answers ENOENT; only a missing program is `no_git`.
    throw new MoveError(Bun.which("git") ? "failed" : "no_git", error.message, { cause: error });
  });
  const stderr = out.timedOut
    ? "git timed out"
    : out.truncated
      ? "git printed too much"
      : out.stderr;
  return {
    ok: out.code === 0 && !out.timedOut && !out.truncated,
    stdout: out.stdout.toString("utf8"),
    stderr,
  };
}

/** Reads a listing too long to keep, line by line. `read` answering true ends it early. */
export async function scanGit(git: Git, args: readonly string[], read: (line: string) => boolean) {
  const signal = AbortSignal.any([git.signal, AbortSignal.timeout(CALL_TIMEOUT_MS)]);
  signal.throwIfAborted();
  const child = Bun.spawn(["git", ...QUIET_CONFIG, ...args], {
    cwd: git.cwd,
    env: git.env,
    stdout: "pipe",
    stderr: "pipe",
    signal,
  });
  const stderr = new Response(child.stderr).text();
  const decoder = new TextDecoder();
  let rest = "";
  for await (const chunk of child.stdout) {
    const lines = (rest + decoder.decode(chunk, { stream: true })).split("\n");
    rest = lines.pop() ?? "";
    if (lines.some(read)) return child.kill();
  }
  const code = await child.exited;
  signal.throwIfAborted();
  if (code !== 0)
    throw new MoveError("failed", `git ${args[0] ?? ""} failed: ${tail(await stderr)}`);
}

export async function mustGit(git: Git, args: readonly string[], input?: string): Promise<string> {
  const result = await tryGit(git, args, input);
  if (!result.ok)
    throw new MoveError("failed", `git ${args[0] ?? ""} failed: ${tail(result.stderr)}`);
  return result.stdout;
}

/** The single line a command answers with. */
export async function line(git: Git, args: readonly string[], input?: string): Promise<string> {
  return (await mustGit(git, args, input)).trim();
}

export const nul = (text: string): string[] => text.split("\0").filter(Boolean);
