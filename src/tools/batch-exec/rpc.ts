import { mkdir, readdir, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { ToolResult } from "../../core/types";
import { settleChildPipe } from "../../util/child-pipe";
import { isObject } from "../../util/json";
import { runApplyPatch } from "../apply-patch/run";
import { applyPatchSpec } from "../apply-patch/schema";
import { runBashTool } from "../bash/run";
import { bashSpec } from "../bash/schema";
import { runEdit } from "../edit/run";
import { editSpec } from "../edit/schema";
import { runGlob } from "../glob/run";
import { globSpec } from "../glob/schema";
import { runGrep } from "../grep/run";
import { grepSpec } from "../grep/schema";
import { runLsp } from "../lsp/run";
import { lspSpec } from "../lsp/schema";
import { readTool } from "../read/tool";
import { defineTool, type Tool, type ToolContext } from "../types";
import { runWrite } from "../write/run";
import { writeSpec } from "../write/schema";
import { type BatchExecSandboxDeps, prepareBatchExecSpawn } from "./sandbox";

const MAX_SCRATCH_CODE_BYTES = 64_000;
export const MAX_CONCURRENT_RPC = 32;

const BLOCKED_DYNAMIC_TOOLS = new Set([
  "batch_exec",
  "done",
  "ask",
  "task",
  "tool_catalog",
  "context",
  "criterion",
]);

const FALLBACK_INNER_TOOLS: Record<string, Tool> = {
  read: readTool(),
  grep: defineTool({
    ...grepSpec,
    provenance: (args) => ({ source: "file", ref: args.path ?? "." }),
    execute: runGrep,
  }),
  glob: defineTool({ ...globSpec, execute: runGlob }),
  edit: defineTool({ ...editSpec, mutating: true, execute: runEdit }),
  write: defineTool({ ...writeSpec, mutating: true, execute: runWrite }),
  apply_patch: defineTool({ ...applyPatchSpec, mutating: true, execute: runApplyPatch }),
  lsp: defineTool({
    ...lspSpec,
    provenance: (args) => ({ source: "file", ref: args.path }),
    execute: runLsp,
  }),
  bash: defineTool({
    ...bashSpec,
    mutating: true,
    timeoutMs: (args) => (args.timeoutMs ? args.timeoutMs + 10_000 : 120_000),
    provenance: (args) => ({
      source: "shell",
      ref: args.command ?? `${args.op ?? "run"} ${args.id ?? "default"}`,
    }),
    execute: runBashTool,
  }),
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
export function scriptCommand(path: string): string[] {
  return Bun.isStandaloneExecutable
    ? [process.execPath, "--script-host", path]
    : [process.execPath, "run", path];
}

/** Bounded semaphore preventing runaway `Promise.all` bursts from exhausting host descriptors. */
export class RpcSemaphore {
  readonly #limit: number;
  #active = 0;
  readonly #queue: Array<() => void> = [];

  constructor(limit: number = MAX_CONCURRENT_RPC) {
    this.#limit = Math.max(1, limit);
  }

  async run<T>(signal: AbortSignal, task: () => Promise<T>): Promise<T> {
    if (signal.aborted) throw new Error("batch_exec aborted");
    if (this.#active >= this.#limit) {
      await new Promise<void>((resolve, reject) => {
        const onAbort = () => {
          const idx = this.#queue.indexOf(onGrant);
          if (idx >= 0) this.#queue.splice(idx, 1);
          reject(new Error("batch_exec aborted"));
        };
        const onGrant = () => {
          signal.removeEventListener("abort", onAbort);
          resolve();
        };
        this.#queue.push(onGrant);
        signal.addEventListener("abort", onAbort, { once: true });
      });
    }
    this.#active += 1;
    try {
      return await task();
    } finally {
      this.#active -= 1;
      const next = this.#queue.shift();
      if (next) next();
    }
  }
}

function recordMutatedPaths(
  toolName: string,
  params: unknown,
  result: ToolResult,
  edited: Set<string>,
): void {
  if (toolName === "edit" || toolName === "write") {
    if (isObject(result.data) && typeof result.data.path === "string") {
      edited.add(result.data.path);
    } else if (isObject(params) && typeof params.path === "string") {
      edited.add(params.path);
    }
    return;
  }
  if (toolName === "apply_patch" && isObject(result.data) && Array.isArray(result.data.files)) {
    for (const item of result.data.files) {
      if (isObject(item) && typeof item.path === "string") edited.add(item.path);
    }
  }
}

async function invokeInnerTool(
  toolName: string,
  tool: Tool,
  params: unknown,
  context: ToolContext,
  edited: Set<string>,
): Promise<unknown> {
  if (!context.invokeTool) {
    throw new Error(`Inner tool '${toolName}' unavailable: invokeTool is not configured.`);
  }
  const res = await context.invokeTool(tool, params, context);
  context.reportProgress?.();
  if (!res.ok) {
    throw new Error(res.error ?? `Tool '${toolName}' failed.`);
  }
  recordMutatedPaths(toolName, params, res, edited);
  return {
    ok: true,
    output: res.output,
    ...(res.data !== undefined ? { data: res.data } : {}),
    ...(res.notice ? { notice: res.notice } : {}),
  };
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
  settleChildPipe(() => proc.stdin.write(payload));
  settleChildPipe(() => proc.stdin.end());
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
    context.reportProgress?.();
    if (timedOut) throw new Error(`Scratch tool '${name}' timed out.`);
    return { stdout, stderr, exitCode };
  } finally {
    clearTimeout(timer);
    context.signal.removeEventListener("abort", onAbort);
  }
}

export async function dispatchBatchRpc(
  method: string,
  params: unknown,
  scratchToolsDir: string,
  context: ToolContext,
  deadlineMs: number,
  edited: Set<string>,
  deps?: BatchExecSandboxDeps,
): Promise<unknown> {
  if (method in FALLBACK_INNER_TOOLS) {
    const innerTool = context.resolveTool?.(method) ?? FALLBACK_INNER_TOOLS[method];
    if (!innerTool) throw new Error(`Inner tool '${method}' is unavailable in this session.`);
    return invokeInnerTool(method, innerTool, params, context, edited);
  }

  if (method === "callTool") {
    if (!isObject(params) || typeof params.name !== "string") {
      throw new Error("callTool requires (name: string, args?: object).");
    }
    const targetName = params.name.trim();
    if (BLOCKED_DYNAMIC_TOOLS.has(targetName)) {
      throw new Error(`Tool '${targetName}' cannot be called recursively inside batch_exec.`);
    }
    const resolved = context.resolveTool?.(targetName) ?? FALLBACK_INNER_TOOLS[targetName];
    if (!resolved) {
      throw new Error(`Tool '${targetName}' is not available in this session.`);
    }
    return invokeInnerTool(resolved.name, resolved, params.args ?? {}, context, edited);
  }

  if (method === "listTools") {
    const names = context.listTools?.() ?? Object.keys(FALLBACK_INNER_TOOLS);
    return names.filter((name) => !BLOCKED_DYNAMIC_TOOLS.has(name)).sort();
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
