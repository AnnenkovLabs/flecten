import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { StringDecoder } from "node:string_decoder";
import { redact } from "../util/redact";

export interface RunOptions {
  signal?: AbortSignal | undefined;
  timeoutMs?: number;
  input?: string | undefined;
  maxBytes?: number;
  onLine?: ((line: string) => void) | undefined;
  env?: Record<string, string>;
}

interface Result {
  ok: boolean;
  code: number;
  stdout: string;
  stderr: string;
  truncated: boolean;
  missing: boolean;
}

const DEFAULT_ENV = {
  GIT_TERMINAL_PROMPT: "0",
  GIT_OPTIONAL_LOCKS: "0",
  GH_PROMPT_DISABLED: "1",
  GH_NO_UPDATE_NOTIFIER: "1",
  NO_COLOR: "1",
  LC_ALL: "C.UTF-8",
};
const MAX_BYTES = 8 * 1024 * 1024;
const PROCESS_GROUPS = process.platform !== "win32";

function failed(stderr: string, missing = false): Result {
  return { ok: false, code: 127, stdout: "", stderr, truncated: false, missing };
}

function lineReader(onLine: RunOptions["onLine"], limit: number) {
  const decoder = new StringDecoder("utf8");
  let pending = "";
  let overflow = false;
  function read(value: string, final = false) {
    if (!onLine) return;
    const lines = value.split("\n");
    for (const [index, line] of lines.entries()) {
      if (pending.length + line.length > limit) overflow = true;
      if (!overflow) pending += line;
      if (final || index < lines.length - 1) {
        const trimmed = pending.trimEnd();
        if (!overflow && trimmed) onLine(redact(trimmed));
        pending = "";
        overflow = false;
      }
    }
  }
  return {
    write: (chunk: Buffer) => {
      if (onLine) read(decoder.write(chunk));
    },
    end: () => read(decoder.end(), true),
  };
}

function execute(
  binary: string,
  cwd: string,
  args: readonly string[],
  options: RunOptions,
): Promise<Result> {
  const { signal, maxBytes = MAX_BYTES, timeoutMs = 30_000, input, onLine } = options;
  if (signal?.aborted) return Promise.resolve(failed("Operation cancelled."));
  return new Promise((resolve) => {
    const child = spawn(binary, [...args], {
      cwd,
      detached: PROCESS_GROUPS,
      stdio: ["pipe", "pipe", "pipe"],
      env: { ...process.env, ...DEFAULT_ENV, ...options.env },
    });
    const output: Buffer[] = [];
    let stderr = Buffer.alloc(0);
    let outputBytes = 0;
    let truncated = false;
    let interruption: string | undefined;
    let killTimer: ReturnType<typeof setTimeout> | undefined;
    let spawnError: NodeJS.ErrnoException | undefined;
    const outLines = lineReader(onLine, maxBytes);
    const errLines = lineReader(onLine, maxBytes);
    child.stdout.on("data", (chunk: Buffer) => {
      outLines.write(chunk);
      const remaining = maxBytes - outputBytes;
      if (chunk.length > remaining) truncated = true;
      if (remaining <= 0) return;
      const kept = chunk.subarray(0, remaining);
      output.push(kept);
      outputBytes += kept.length;
    });
    child.stderr.on("data", (chunk: Buffer) => {
      errLines.write(chunk);
      if (chunk.length + stderr.length > maxBytes) truncated = true;
      const kept = chunk.subarray(Math.max(0, chunk.length - maxBytes));
      stderr = Buffer.concat([
        stderr.subarray(Math.max(0, stderr.length + kept.length - maxBytes)),
        kept,
      ]);
    });
    child.stdin.on("error", () => {});
    child.on("error", (error: NodeJS.ErrnoException) => {
      spawnError = error;
    });

    function kill(name: NodeJS.Signals) {
      try {
        if (PROCESS_GROUPS && child.pid !== undefined) process.kill(-child.pid, name);
        else child.kill(name);
      } catch {
        // The process group may have already exited.
      }
    }
    function stop(reason: string) {
      if (interruption) return;
      interruption = reason;
      kill("SIGTERM");
      killTimer = setTimeout(() => kill("SIGKILL"), 1500);
    }
    const abort = () => stop("Operation cancelled.");
    const timer = setTimeout(() => stop("Operation timed out."), timeoutMs);
    signal?.addEventListener("abort", abort, { once: true });
    child.on("close", (code) => {
      clearTimeout(timer);
      if (killTimer) clearTimeout(killTimer);
      signal?.removeEventListener("abort", abort);
      outLines.end();
      errLines.end();
      if (spawnError) {
        resolve(failed(spawnError.message, spawnError.code === "ENOENT" && existsSync(cwd)));
        return;
      }
      resolve({
        ok: code === 0 && !interruption,
        code: code ?? 1,
        stdout: Buffer.concat(output).toString("utf8"),
        stderr: interruption ?? stderr.toString("utf8"),
        truncated,
        missing: false,
      });
    });
    child.stdin.end(input);
  });
}

export async function run(
  binary: "git" | "gh",
  cwd: string,
  args: readonly string[],
  options: RunOptions = {},
): Promise<Result> {
  let result = await execute(binary, cwd, args, options);
  if (binary === "gh" && result.missing) {
    for (const folder of ["/opt/homebrew/bin", "/usr/local/bin", join(homedir(), ".local/bin")]) {
      result = await execute(join(folder, binary), cwd, args, options);
      if (!result.missing) break;
    }
  }
  return result;
}

export function gitError(result: Pick<Result, "stderr" | "code">): Error {
  return new Error(
    redact(result.stderr).trim().slice(-600) || `git exited with code ${result.code}.`,
  );
}

export async function mustGit(
  cwd: string,
  args: readonly string[],
  options?: RunOptions,
): Promise<string> {
  const result = await run("git", cwd, args, options);
  if (!result.ok) throw gitError(result);
  return result.stdout;
}

export async function repoTop(cwd: string, options?: RunOptions): Promise<string | undefined> {
  const result = await run("git", cwd, ["rev-parse", "--show-toplevel"], options);
  return result.ok ? result.stdout.slice(0, -1) : undefined;
}
