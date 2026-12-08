import { mkdir, readdir, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ToolResult } from "../../core/types";
import { foldCommandOutput, smartExcerptCommandOutput } from "../../terminal/output-fold";
import { isObject } from "../../util/json";
import { runEdit } from "../edit/run";
import { editSpec } from "../edit/schema";
import { runGlob } from "../glob/run";
import { globSpec } from "../glob/schema";
import { runGrep } from "../grep/run";
import { grepSpec } from "../grep/schema";
import { readTool } from "../read/tool";
import { defineTool, type Tool, type ToolContext } from "../types";
import { prepareScratch } from "../util/scratch";
import { type BatchExecSandboxDeps, prepareBatchExecSpawn } from "./sandbox";
import type { BatchExecArgs } from "./schema";

const DEFAULT_TIMEOUT_MS = 30_000;
const MAX_OUTPUT_BYTES = 16_384;
const MAX_OUTPUT_LINES = 400;
const MAX_SCRATCH_CODE_BYTES = 64_000;
const RPC_PREFIX = "__FLECTEN_RPC__:";

const INNER_TOOLS: Record<string, Tool> = {
  read: readTool(),
  grep: defineTool({
    ...grepSpec,
    provenance: (args) => ({ source: "file", ref: args.path ?? "." }),
    execute: runGrep,
  }),
  glob: defineTool({ ...globSpec, execute: runGlob }),
  edit: defineTool({ ...editSpec, mutating: true, execute: runEdit }),
};

export function isValidScratchToolName(name: string): boolean {
  if (name.length < 1 || name.length > 48) return false;
  for (let i = 0; i < name.length; i += 1) {
    const code = name.charCodeAt(i);
    const isLower = code >= 97 && code <= 122;
    const isUpper = code >= 65 && code <= 90;
    const isDigit = code >= 48 && code <= 57;
    const isDashOrUnderscore = code === 45 || code === 95;
    if (!isLower && !isUpper && !isDigit && !isDashOrUnderscore) return false;
  }
  return true;
}

/** Bun runs a script directly; the compiled agent re-enters itself as a script host. */
function scriptCommand(path: string): string[] {
  return Bun.isStandaloneExecutable
    ? [process.execPath, "--script-host", path]
    : [process.execPath, "run", path];
}

function resolveScratchBase(context: ToolContext): string {
  return context.scratchDir ?? join(tmpdir(), "flecten-batch-exec", context.sessionId);
}

function buildRunnerSource(userCode: string): string {
  return [
    `const RPC_PREFIX = ${JSON.stringify(RPC_PREFIX)};`,
    "let nextId = 1;",
    "const pending = new Map();",
    "let stdinBuffer = '';",
    "const decoder = new TextDecoder();",
    "const reader = Bun.stdin.stream().getReader();",
    "let readerClosed = false;",
    "",
    "async function pumpStdin() {",
    "  try {",
    "    while (true) {",
    "      const { value, done } = await reader.read();",
    "      if (done) break;",
    "      stdinBuffer += decoder.decode(value, { stream: true });",
    "      let nl = stdinBuffer.indexOf('\\n');",
    "      while (nl !== -1) {",
    "        const line = stdinBuffer.slice(0, nl);",
    "        stdinBuffer = stdinBuffer.slice(nl + 1);",
    "        if (line.startsWith(RPC_PREFIX)) {",
    "          const msg = JSON.parse(line.slice(RPC_PREFIX.length));",
    "          const entry = pending.get(msg.id);",
    "          if (entry) {",
    "            pending.delete(msg.id);",
    "            if (msg.ok) entry.resolve(msg.result);",
    "            else entry.reject(new Error(msg.error || 'RPC call failed'));",
    "          }",
    "        }",
    "        nl = stdinBuffer.indexOf('\\n');",
    "      }",
    "    }",
    "  } catch {",
    "  } finally {",
    "    readerClosed = true;",
    "    for (const entry of pending.values()) entry.reject(new Error('RPC channel closed'));",
    "    pending.clear();",
    "  }",
    "}",
    "const stdinLoop = pumpStdin();",
    "",
    "function rpc(method, params) {",
    "  return new Promise((resolve, reject) => {",
    "    if (readerClosed) return reject(new Error('RPC channel closed'));",
    "    const id = nextId++;",
    "    pending.set(id, { resolve, reject });",
    "    process.stdout.write(RPC_PREFIX + JSON.stringify({ id, method, params }) + '\\n');",
    "  });",
    "}",
    "",
    "const read = (args) => rpc('read', args);",
    "const grep = (args) => rpc('grep', args);",
    "const glob = (args) => rpc('glob', args);",
    "const edit = (args) => rpc('edit', args);",
    "const saveScratchTool = (name, code) => rpc('saveScratchTool', { name, code });",
    "const listScratchTools = () => rpc('listScratchTools', {});",
    "const runScratchTool = (name, args) => rpc('runScratchTool', { name, args });",
    "",
    "try {",
    "  const __value = await (async () => {",
    userCode,
    "  })();",
    "  if (__value !== undefined) {",
    "    process.stdout.write(RPC_PREFIX + JSON.stringify({ type: 'return', value: __value }) + '\\n');",
    "  }",
    "} catch (err) {",
    "  const message = err instanceof Error ? err.message : String(err);",
    "  process.stdout.write(RPC_PREFIX + JSON.stringify({ type: 'error', error: message }) + '\\n');",
    "  process.exitCode = 1;",
    "} finally {",
    "  await reader.cancel().catch(() => {});",
    "  await stdinLoop.catch(() => {});",
    "}",
    "",
  ].join("\n");
}

async function handleScratchToolRun(
  name: string,
  args: unknown,
  scratchToolsDir: string,
  context: ToolContext,
  deadlineMs: number,
  deps?: BatchExecSandboxDeps,
): Promise<{ stdout: string; stderr: string; exitCode: number }> {
  if (!isValidScratchToolName(name)) {
    throw new Error("Invalid scratch tool name: use 1-48 alphanumeric, '-', or '_' characters.");
  }
  const toolPath = join(scratchToolsDir, `${name}.ts`);
  try {
    const info = await stat(toolPath);
    if (!info.isFile()) throw new Error(`Scratch tool not found: ${name}`);
  } catch {
    throw new Error(`Scratch tool not found: ${name}`);
  }
  const remaining = Math.max(250, deadlineMs - Date.now());
  const payload = JSON.stringify(args ?? {});
  const prepared = prepareBatchExecSpawn(
    scriptCommand(toolPath),
    scratchToolsDir,
    context,
    { FLECTEN_TOOL_ARGS: payload },
    deps,
  );
  if (!prepared.ok) throw new Error(prepared.error);
  const proc = Bun.spawn(prepared.cmd, {
    cwd: context.cwd,
    stdin: "pipe",
    stdout: "pipe",
    stderr: "pipe",
    env: prepared.env,
  });
  proc.stdin.write(payload);
  proc.stdin.end();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    proc.kill();
  }, remaining);
  const onAbort = () => proc.kill();
  context.signal.addEventListener("abort", onAbort, { once: true });
  try {
    const [stdout, stderr, exitCode] = await Promise.all([
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
      proc.exited,
    ]);
    if (timedOut) throw new Error(`Scratch tool '${name}' timed out.`);
    return { stdout, stderr, exitCode };
  } finally {
    clearTimeout(timer);
    context.signal.removeEventListener("abort", onAbort);
  }
}

async function dispatchRpc(
  method: string,
  params: unknown,
  scratchToolsDir: string,
  context: ToolContext,
  deadlineMs: number,
  deps?: BatchExecSandboxDeps,
): Promise<unknown> {
  const innerTool = INNER_TOOLS[method];
  if (innerTool) {
    if (!context.invokeTool) {
      throw new Error(`Inner tool '${method}' unavailable: invokeTool is not configured.`);
    }
    const res = await context.invokeTool(innerTool, params, context);
    if (!res.ok) {
      throw new Error(res.error ?? `Tool '${method}' failed.`);
    }
    return {
      ok: true,
      output: res.output,
      ...(res.data !== undefined ? { data: res.data } : {}),
      ...(res.notice ? { notice: res.notice } : {}),
    };
  }
  if (method === "saveScratchTool") {
    if (!isObject(params) || typeof params.name !== "string" || typeof params.code !== "string") {
      throw new Error("saveScratchTool requires (name: string, code: string).");
    }
    if (!isValidScratchToolName(params.name)) {
      throw new Error("Invalid scratch tool name: use 1-48 alphanumeric, '-', or '_' characters.");
    }
    if (params.code.length === 0 || params.code.length > MAX_SCRATCH_CODE_BYTES) {
      throw new Error(`Scratch tool code must be 1 to ${MAX_SCRATCH_CODE_BYTES} characters.`);
    }
    await mkdir(scratchToolsDir, { recursive: true });
    const filePath = join(scratchToolsDir, `${params.name}.ts`);
    await writeFile(filePath, params.code, "utf8");
    return { name: params.name, path: filePath };
  }
  if (method === "listScratchTools") {
    try {
      const entries = await readdir(scratchToolsDir);
      return entries
        .filter((entry) => entry.endsWith(".ts"))
        .map((entry) => entry.slice(0, -3))
        .sort();
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code === "ENOENT") return [];
      throw err;
    }
  }
  if (method === "runScratchTool") {
    if (!isObject(params) || typeof params.name !== "string") {
      throw new Error("runScratchTool requires (name: string, args?: unknown).");
    }
    return handleScratchToolRun(
      params.name,
      params.args,
      scratchToolsDir,
      context,
      deadlineMs,
      deps,
    );
  }
  throw new Error(`Unknown RPC method: ${method}`);
}

export async function runBatchExec(
  args: BatchExecArgs,
  context: ToolContext,
  deps?: BatchExecSandboxDeps,
): Promise<ToolResult> {
  const timeoutMs = args.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  const deadlineMs = Date.now() + timeoutMs;
  await prepareScratch(context.scratchDir);
  const scratchBase = resolveScratchBase(context);
  const runnerDir = join(scratchBase, "batch-exec");
  const scratchToolsDir = join(scratchBase, "tools");
  await mkdir(runnerDir, { recursive: true });
  const runnerPath = join(runnerDir, `run-${crypto.randomUUID()}.ts`);
  await writeFile(runnerPath, buildRunnerSource(args.code), "utf8");

  let timedOut = false;
  let aborted = context.signal.aborted;
  const stdoutLines: string[] = [];
  let returnValue: unknown;
  let hasReturnValue = false;
  let scriptError: string | undefined;
  const edited = new Set<string>();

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
      try {
        proc.stdin.write(`${RPC_PREFIX}${JSON.stringify(reply)}\n`);
      } catch {
        // Subprocess already closed stdin.
      }
    };

    const handleLine = (line: string): void => {
      if (!line.startsWith(RPC_PREFIX)) {
        stdoutLines.push(line);
        return;
      }
      let frame: unknown;
      try {
        frame = JSON.parse(line.slice(RPC_PREFIX.length));
      } catch {
        stdoutLines.push(line);
        return;
      }
      if (!isObject(frame)) return;
      if (frame.type === "return") {
        hasReturnValue = true;
        returnValue = frame.value;
        return;
      }
      if (frame.type === "error") {
        scriptError = typeof frame.error === "string" ? frame.error : "Script error";
        return;
      }
      if (typeof frame.id === "number" && typeof frame.method === "string") {
        const id = frame.id;
        const method = frame.method;
        const params = frame.params;
        const task = dispatchRpc(method, params, scratchToolsDir, context, deadlineMs, deps)
          .then((result) => {
            if (method === "edit" && isObject(params) && typeof params.path === "string") {
              edited.add(params.path);
            }
            sendReply({ id, ok: true, result });
          })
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
      const [, stderrText, exitCode] = await Promise.all([
        readStdout(),
        new Response(proc.stderr).text(),
        proc.exited,
      ]);
      await Promise.allSettled(rpcTasks);

      const parts: string[] = [];
      const userOut = stdoutLines.join("\n").trimEnd();
      if (userOut) parts.push(userOut);
      if (hasReturnValue) {
        parts.push(
          typeof returnValue === "string" ? returnValue : JSON.stringify(returnValue, null, 2),
        );
      }
      const trimmedErr = stderrText.trim();
      if (trimmedErr) parts.push(`stderr:\n${trimmedErr}`);

      const folded = foldCommandOutput(parts.join("\n"), exitCode);
      const excerpt = smartExcerptCommandOutput(folded, MAX_OUTPUT_BYTES, MAX_OUTPUT_LINES);

      if (aborted) return { ok: false, output: excerpt.text, error: "batch_exec aborted." };
      if (timedOut) {
        return {
          ok: false,
          output: excerpt.text,
          error: `batch_exec timed out after ${timeoutMs}ms.`,
        };
      }
      if (scriptError !== undefined || exitCode !== 0) {
        return {
          ok: false,
          output: excerpt.text,
          error: scriptError ?? (trimmedErr || `batch_exec exited with code ${exitCode}.`),
        };
      }
      return {
        ok: true,
        output: excerpt.text,
        data: {
          kind: "batch_exec",
          edited: [...edited],
          ...(hasReturnValue ? { value: returnValue } : {}),
        },
      };
    } finally {
      clearTimeout(timer);
      context.signal.removeEventListener("abort", onAbort);
      try {
        proc.stdin.end();
      } catch {
        // Already closed.
      }
    }
  } finally {
    await rm(runnerPath, { force: true }).catch(() => {});
  }
}
