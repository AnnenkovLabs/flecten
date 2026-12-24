import { mkdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ToolResult } from "../../core/types";
import { foldCommandOutput, smartExcerptCommandOutput } from "../../terminal/output-fold";
import { canonicalPath } from "../../util/canonical-path";
import { settleChildPipe } from "../../util/child-pipe";
import { isObject } from "../../util/json";
import type { ToolContext } from "../types";
import { prepareScratch } from "../util/scratch";
import {
  dispatchBatchRpc,
  isValidScratchToolName,
  MAX_CONCURRENT_RPC,
  RpcSemaphore,
  scriptCommand,
} from "./rpc";
import { buildRunnerSource, RPC_PREFIX, remapRunnerStderr } from "./runner";
import { type BatchExecSandboxDeps, prepareBatchExecSpawn } from "./sandbox";
import type { BatchExecArgs } from "./schema";

const DEFAULT_TIMEOUT_MS = 30_000;
const MAX_OUTPUT_BYTES = 24_576;
const MAX_OUTPUT_LINES = 500;
const COMPACT_JSON_THRESHOLD = 2_048;

export { isValidScratchToolName };

function resolveScratchBase(context: ToolContext): string {
  return context.scratchDir ?? join(tmpdir(), "flecten-batch-exec", context.sessionId);
}

function formatReturnValue(value: unknown): string {
  if (typeof value === "string") return value;
  const compact = JSON.stringify(value);
  if (compact === undefined) return String(value);
  if (compact.length > COMPACT_JSON_THRESHOLD) return compact;
  return JSON.stringify(value, null, 2);
}

function formatScriptError(
  message: string,
  line: number | undefined,
  col: number | undefined,
): string {
  if (typeof line === "number" && line >= 1) {
    const loc = typeof col === "number" && col >= 1 ? `${line}:${col}` : `${line}`;
    return `Error at snippet line ${loc}: ${message}`;
  }
  return message;
}

function withEditedNote(error: string, edited: readonly string[]): string {
  if (edited.length === 0) return error;
  return `${error} (already edited before failure: ${edited.join(", ")})`;
}

export async function runBatchExec(
  args: BatchExecArgs,
  context: ToolContext,
  deps?: BatchExecSandboxDeps,
): Promise<ToolResult> {
  const timeoutMs = args.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  const deadlineMs = Date.now() + timeoutMs;
  await prepareScratch(context.scratchDir);
  // The macOS sandbox knows folders by their real path: a script named through a link is not found.
  const scratchBase = canonicalPath(resolveScratchBase(context));
  const runnerDir = join(scratchBase, "batch-exec");
  const scratchToolsDir = join(scratchBase, "tools");
  await mkdir(runnerDir, { recursive: true });
  const runnerBasename = `run-${crypto.randomUUID()}.ts`;
  const runnerPath = join(runnerDir, runnerBasename);
  const built = buildRunnerSource(args.code, runnerBasename);
  await writeFile(runnerPath, built.source, "utf8");

  let timedOut = false;
  let aborted = context.signal.aborted;
  const stdoutLines: string[] = [];
  let returnValue: unknown;
  let hasReturnValue = false;
  let scriptError: string | undefined;
  const edited = new Set<string>();
  const semaphore = new RpcSemaphore(MAX_CONCURRENT_RPC);

  try {
    if (aborted) return { ok: false, output: "", error: "batch_exec aborted before start." };
    const prepared = prepareBatchExecSpawn(
      scriptCommand(runnerPath),
      runnerDir,
      context,
      undefined,
      deps,
    );
    if (!prepared.ok) return { ok: false, output: "", error: prepared.error };
    const proc = Bun.spawn(prepared.cmd, {
      cwd: context.cwd,
      stdin: "pipe",
      stdout: "pipe",
      stderr: "pipe",
      env: prepared.env,
    });

    const timer = setTimeout(() => {
      timedOut = true;
      proc.kill();
    }, timeoutMs);
    const onAbort = () => {
      aborted = true;
      proc.kill();
    };
    context.signal.addEventListener("abort", onAbort, { once: true });

    const rpcTasks: Promise<void>[] = [];
    const sendReply = (reply: Record<string, unknown>): void => {
      settleChildPipe(() => proc.stdin.write(`${RPC_PREFIX}${JSON.stringify(reply)}\n`));
    };

    const handleLine = (line: string): void => {
      const rpcAt = line.indexOf(RPC_PREFIX);
      if (rpcAt === -1) {
        stdoutLines.push(line);
        return;
      }
      if (rpcAt > 0) stdoutLines.push(line.slice(0, rpcAt));
      let frame: unknown;
      try {
        frame = JSON.parse(line.slice(rpcAt + RPC_PREFIX.length));
      } catch {
        stdoutLines.push(line.slice(rpcAt));
        return;
      }
      if (!isObject(frame)) return;
      if (frame.type === "return") {
        hasReturnValue = true;
        returnValue = frame.value;
        return;
      }
      if (frame.type === "error") {
        const rawMessage = typeof frame.error === "string" ? frame.error : "Script error";
        const errLine = typeof frame.line === "number" ? frame.line : undefined;
        const errCol = typeof frame.col === "number" ? frame.col : undefined;
        scriptError = formatScriptError(rawMessage, errLine, errCol);
        return;
      }
      if (typeof frame.id === "number" && typeof frame.method === "string") {
        const id = frame.id;
        const method = frame.method;
        const params = frame.params;
        const task = semaphore
          .run(context.signal, () =>
            dispatchBatchRpc(method, params, scratchToolsDir, context, deadlineMs, edited, deps),
          )
          .then((result) => sendReply({ id, ok: true, result }))
          .catch((err: unknown) =>
            sendReply({ id, ok: false, error: err instanceof Error ? err.message : String(err) }),
          );
        rpcTasks.push(task);
      }
    };

    const readStdout = async (): Promise<void> => {
      const reader = proc.stdout.getReader();
      const decoder = new TextDecoder();
      let buffer = "";
      try {
        while (true) {
          const { value, done } = await reader.read();
          if (done) break;
          buffer += decoder.decode(value, { stream: true });
          let nl = buffer.indexOf("\n");
          while (nl !== -1) {
            handleLine(buffer.slice(0, nl));
            buffer = buffer.slice(nl + 1);
            nl = buffer.indexOf("\n");
          }
        }
        buffer += decoder.decode();
        if (buffer.length > 0) handleLine(buffer);
      } finally {
        reader.releaseLock();
      }
    };

    try {
      const [, rawStderrText, exitCode] = await Promise.all([
        readStdout(),
        new Response(proc.stderr).text(),
        proc.exited,
      ]);
      await Promise.allSettled(rpcTasks);

      const editedList = [...edited];
      const remappedErr = remapRunnerStderr(
        rawStderrText.trim(),
        runnerBasename,
        built.userCodeStartLine,
      );

      const parts: string[] = [];
      const userOut = stdoutLines.join("\n").trimEnd();
      if (userOut) parts.push(userOut);
      if (hasReturnValue) parts.push(formatReturnValue(returnValue));
      if (remappedErr) parts.push(`stderr:\n${remappedErr}`);

      const folded = foldCommandOutput(parts.join("\n"), exitCode);
      const excerpt = smartExcerptCommandOutput(folded, MAX_OUTPUT_BYTES, MAX_OUTPUT_LINES);
      const failureData =
        editedList.length > 0 ? { data: { kind: "batch_exec", edited: editedList } } : {};

      if (aborted) {
        return {
          ok: false,
          output: excerpt.text,
          error: withEditedNote("batch_exec aborted.", editedList),
          ...failureData,
        };
      }
      if (timedOut) {
        return {
          ok: false,
          output: excerpt.text,
          error: withEditedNote(`batch_exec timed out after ${timeoutMs}ms.`, editedList),
          ...failureData,
        };
      }
      if (scriptError !== undefined || exitCode !== 0) {
        const baseError =
          scriptError ?? (remappedErr || `batch_exec exited with code ${exitCode}.`);
        return {
          ok: false,
          output: excerpt.text,
          error: withEditedNote(baseError, editedList),
          ...failureData,
        };
      }
      return {
        ok: true,
        output: excerpt.text,
        data: {
          kind: "batch_exec",
          edited: editedList,
          ...(hasReturnValue ? { value: returnValue } : {}),
        },
      };
    } finally {
      clearTimeout(timer);
      context.signal.removeEventListener("abort", onAbort);
      settleChildPipe(() => proc.stdin.end());
    }
  } finally {
    await rm(runnerPath, { force: true }).catch(() => {});
  }
}
