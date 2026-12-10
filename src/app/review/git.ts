const GIT_TIMEOUT_MS = 20_000;
const KILL_GRACE_MS = 1_500;
const MAX_STDOUT_BYTES = 6 * 1024 * 1024;
const MAX_STDERR_BYTES = 64 * 1024;

export interface GitResult {
  /** The command exited with code 0, or its output was cut at the byte limit on purpose. */
  ok: boolean;
  stdout: string;
  stderr: string;
  /** stdout reached the byte limit and the process was stopped. */
  truncated: boolean;
}

export interface GitOptions {
  signal?: AbortSignal | undefined;
  maxBytes?: number | undefined;
  timeoutMs?: number | undefined;
}

type GitProcess = Bun.Subprocess<"ignore", "pipe", "pipe">;

async function readBounded(
  stream: ReadableStream<Uint8Array>,
  maxBytes: number,
  onLimit?: () => void,
): Promise<{ text: string; truncated: boolean }> {
  const reader = stream.getReader();
  const decoder = new TextDecoder();
  let text = "";
  let collected = 0;
  let truncated = false;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (!value || value.byteLength === 0) continue;
      const remaining = maxBytes - collected;
      if (value.byteLength > remaining) {
        text += decoder.decode(value.subarray(0, Math.max(0, remaining)), { stream: true });
        truncated = true;
        onLimit?.();
        await reader.cancel().catch(() => undefined);
        break;
      }
      text += decoder.decode(value, { stream: true });
      collected += value.byteLength;
    }
    text += decoder.decode();
    return { text, truncated };
  } finally {
    reader.releaseLock();
  }
}

function terminate(proc: GitProcess): () => void {
  try {
    proc.kill("SIGTERM");
  } catch {
    return () => undefined;
  }
  const escalated = setTimeout(() => {
    if (proc.exitCode !== null) return;
    try {
      proc.kill("SIGKILL");
    } catch {
      // The process already exited.
    }
  }, KILL_GRACE_MS);
  escalated.unref?.();
  return () => clearTimeout(escalated);
}

const failed = (stderr: string): GitResult => ({ ok: false, stdout: "", stderr, truncated: false });

/**
 * Runs one read-only git command with bounded output, a timeout and cancellation. Arguments
 * never pass through a shell. Failures are returned, not thrown: callers decide what a
 * missing ref or a missing repository means.
 */
export async function git(
  cwd: string,
  args: readonly string[],
  options: GitOptions = {},
): Promise<GitResult> {
  if (options.signal?.aborted) return failed("cancelled");
  let proc: GitProcess;
  try {
    proc = Bun.spawn(["git", "--no-optional-locks", "--literal-pathspecs", ...args], {
      cwd,
      env: { ...globalThis.process.env, GIT_TERMINAL_PROMPT: "0" },
      stdout: "pipe",
      stderr: "pipe",
      stdin: "ignore",
    });
  } catch {
    return failed("Git is not available.");
  }
  let interrupted = false;
  let cancelEscalation: (() => void) | undefined;
  const stopProc = (): void => {
    if (!cancelEscalation) cancelEscalation = terminate(proc);
  };
  const interrupt = (): void => {
    interrupted = true;
    stopProc();
  };
  const timer = setTimeout(interrupt, options.timeoutMs ?? GIT_TIMEOUT_MS);
  timer.unref?.();
  options.signal?.addEventListener("abort", interrupt, { once: true });
  try {
    const [out, err, code] = await Promise.all([
      readBounded(proc.stdout, options.maxBytes ?? MAX_STDOUT_BYTES, stopProc),
      readBounded(proc.stderr, MAX_STDERR_BYTES),
      proc.exited,
    ]);
    if (interrupted) return failed("Git command timed out or was cancelled.");
    const ok = code === 0 || out.truncated;
    return { ok, stdout: out.text, stderr: err.text.trim(), truncated: out.truncated };
  } finally {
    clearTimeout(timer);
    options.signal?.removeEventListener("abort", interrupt);
    cancelEscalation?.();
  }
}

/** The trimmed output of a command that must succeed, or undefined. */
export async function gitLine(
  cwd: string,
  args: readonly string[],
  signal?: AbortSignal,
): Promise<string | undefined> {
  const result = await git(cwd, args, { signal });
  if (!result.ok) return undefined;
  const line = result.stdout.trim();
  return line.length > 0 ? line : undefined;
}
