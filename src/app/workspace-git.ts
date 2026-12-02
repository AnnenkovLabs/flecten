import { z } from "zod";
import { redact } from "../util/redact";
import { previewFile } from "./file-preview";

const GIT_TIMEOUT_MS = 15_000;
const KILL_GRACE_MS = 1_500;
const MAX_STATUS_BYTES = 2 * 1024 * 1024;
const MAX_DIFF_BYTES = 512 * 1024;
const MAX_STDERR_BYTES = 64 * 1024;

const Command = z.discriminatedUnion("action", [
  z.object({ action: z.literal("status") }),
  z.object({ action: z.literal("diff"), path: z.string().min(1), staged: z.boolean() }),
  z.object({ action: z.enum(["stage", "unstage"]), path: z.string().min(1) }),
  z.object({ action: z.literal("commit"), message: z.string().trim().min(1).max(10000) }),
]);

interface GitEntry {
  path: string;
  original?: string;
  index: string;
  worktree: string;
}

interface GitOptions {
  allowFailure?: boolean;
  maxStdoutBytes?: number;
  truncateOnLimit?: boolean;
}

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
      if (collected >= maxBytes) {
        truncated = true;
        onLimit?.();
        await reader.cancel().catch(() => undefined);
        break;
      }
      const remaining = maxBytes - collected;
      if (value.byteLength > remaining) {
        text += decoder.decode(value.subarray(0, remaining), { stream: true });
        collected = maxBytes;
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

function terminate(proc: Bun.Subprocess<"ignore", "pipe", "pipe">): () => void {
  let escalated: ReturnType<typeof setTimeout> | undefined;
  try {
    proc.kill("SIGTERM");
  } catch {
    return () => undefined;
  }
  escalated = setTimeout(() => {
    if (proc.exitCode === null) {
      try {
        proc.kill("SIGKILL");
      } catch {
        // Process already exited.
      }
    }
  }, KILL_GRACE_MS);
  escalated.unref?.();
  return () => {
    if (escalated !== undefined) clearTimeout(escalated);
  };
}

async function git(cwd: string, args: string[], options: GitOptions = {}): Promise<string> {
  const {
    allowFailure = false,
    maxStdoutBytes = MAX_STATUS_BYTES,
    truncateOnLimit = false,
  } = options;
  let proc: Bun.Subprocess<"ignore", "pipe", "pipe">;
  try {
    proc = Bun.spawn(["git", "--no-optional-locks", "--literal-pathspecs", ...args], {
      cwd,
      env: { ...globalThis.process.env, GIT_TERMINAL_PROMPT: "0" },
      stdout: "pipe",
      stderr: "pipe",
      stdin: "ignore",
    });
  } catch (error) {
    if (allowFailure) return "";
    throw new Error(
      redact(error instanceof Error ? error.message : String(error)) ||
        "Git is not available. Install Git to use Source Control.",
    );
  }
  let timedOut = false;
  let cancelEscalation: (() => void) | undefined;
  const stopProc = (): void => {
    if (!cancelEscalation) cancelEscalation = terminate(proc);
  };
  const timer = setTimeout(() => {
    timedOut = true;
    stopProc();
  }, GIT_TIMEOUT_MS);
  timer.unref?.();
  try {
    const [stdoutResult, stderrResult, code] = await Promise.all([
      readBounded(proc.stdout, maxStdoutBytes, stopProc),
      readBounded(proc.stderr, MAX_STDERR_BYTES),
      proc.exited,
    ]);
    if (timedOut) {
      if (allowFailure) return "";
      throw new Error("Git command timed out. Check repository status.");
    }
    if (stdoutResult.truncated && truncateOnLimit) return stdoutResult.text;
    if (code !== 0 && !allowFailure)
      throw new Error(
        redact(stderrResult.text.trim()) || "Git command failed. Check repository status.",
      );
    return code === 0 ? stdoutResult.text : "";
  } finally {
    clearTimeout(timer);
    cancelEscalation?.();
  }
}

async function status(
  cwd: string,
): Promise<{ branch: string; entries: GitEntry[]; repository: boolean }> {
  if (!(await git(cwd, ["rev-parse", "--is-inside-work-tree"], { allowFailure: true })).trim())
    return { branch: "", entries: [], repository: false };
  // Bounded streaming (MAX_STATUS_BYTES) caps memory even in repos with huge untracked trees.
  const raw = await git(
    cwd,
    ["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", "."],
    {
      maxStdoutBytes: MAX_STATUS_BYTES,
      truncateOnLimit: true,
    },
  );
  const records = raw.split("\0");
  // Drop a partial trailing record when stdout hit the byte cap mid-entry.
  if (raw.length > 0 && !raw.endsWith("\0")) records.pop();
  const prefix = (await git(cwd, ["rev-parse", "--show-prefix"])).trim();
  const entries: GitEntry[] = [];
  for (let index = 0; index < records.length; index += 1) {
    const record = records[index];
    if (!record || record.length < 4) continue;
    const rawPath = record.slice(3);
    const path = prefix && rawPath.startsWith(prefix) ? rawPath.slice(prefix.length) : rawPath;
    const entry: GitEntry = { path, index: record[0] ?? " ", worktree: record[1] ?? " " };
    if ([entry.index, entry.worktree].some((state) => state === "R" || state === "C"))
      entry.original = records[++index] ?? "";
    if (entry.original && prefix && entry.original.startsWith(prefix))
      entry.original = entry.original.slice(prefix.length);
    if (![".git", ".flecten", ".liquid", ".flecten-migration"].includes(path.split("/")[0] ?? ""))
      entries.push(entry);
  }
  const branch =
    (await git(cwd, ["branch", "--show-current"])).trim() ||
    (await git(cwd, ["rev-parse", "--short", "HEAD"], { allowFailure: true })).trim();
  return { branch, entries, repository: true };
}

/** All mutations are explicit UI actions. Arguments never pass through a shell. */
export async function workspaceGit(cwd: string, input: unknown): Promise<unknown> {
  const command = Command.parse(input);
  const current = await status(cwd);
  if (command.action === "status") return current;
  if (!current.repository) throw new Error("No Git repository in this folder.");
  if (command.action === "commit") {
    const prefix = (await git(cwd, ["rev-parse", "--show-prefix"])).trim();
    const visible = new Set(
      current.entries
        .filter((entry) => entry.index !== " " && entry.index !== "?")
        .flatMap((entry) => [entry.path, ...(entry.original ? [entry.original] : [])])
        .map((path) => prefix + path),
    );
    const staged = (await git(cwd, ["diff", "--cached", "--name-only", "-z"]))
      .split("\0")
      .filter(Boolean);
    if (staged.some((path) => !visible.has(path)))
      throw new Error(
        "Staged changes include files outside the open project. Open the repository root to commit.",
      );
    await git(cwd, ["commit", "-m", command.message]);
    return status(cwd);
  }
  const entry = current.entries.find((entry) => entry.path === command.path);
  if (!entry) throw new Error("Change no longer exists. Refresh Git status.");
  if (command.action === "diff") {
    const text =
      entry.index === "?"
        ? (await previewFile(cwd, entry.path)).text
        : await git(
            cwd,
            [
              "diff",
              "--no-ext-diff",
              "--no-textconv",
              ...(command.staged ? ["--cached"] : []),
              "--",
              entry.path,
            ],
            { maxStdoutBytes: MAX_DIFF_BYTES, truncateOnLimit: true },
          );
    return {
      path: entry.path,
      text: redact(text).slice(0, MAX_DIFF_BYTES),
      staged: command.staged,
    };
  }
  const paths = entry.original ? [entry.original, entry.path] : [entry.path];
  if (command.action === "stage") await git(cwd, ["add", "--", ...paths]);
  else if ((await git(cwd, ["rev-parse", "--verify", "HEAD"], { allowFailure: true })).trim())
    await git(cwd, ["restore", "--staged", "--", ...paths]);
  else await git(cwd, ["rm", "--cached", "--", ...paths]);
  return status(cwd);
}
