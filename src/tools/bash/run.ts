import { stat } from "node:fs/promises";
import type { ToolResult } from "../../core/types";
import {
  detectSandbox,
  type RunSandboxOptions,
  type RunSandboxResult,
  runSandboxed,
  type SandboxDetection,
} from "../../security/os-sandbox";
import { PROTECTED_OUTPUT_TRUNCATED } from "../../security/provider-secrets/output-buffer";
import type { TerminalManager } from "../../terminal/manager";
import { ProcessOutputLog } from "../../terminal/output-log";
import { createProcessScope } from "../../terminal/process-scope";
import { killProcessTree } from "../../terminal/process-tree";
import { cleanTerminalStreamText } from "../../terminal/report";
import { ResourceMonitor, withResourceLimits } from "../../terminal/resources";
import {
  DEFAULT_TERMINAL_SETTINGS,
  defaultTerminalShell,
  type TerminalResourceLimits,
} from "../../terminal/settings";
import { resolveShell, shellCommand } from "../../terminal/shell";
import { isObject } from "../../util/json";
import { seconds } from "../jobs/view";
import { withShellCheckpoint } from "../shell-checkpoint";
import type { OsSandboxContext, ToolContext } from "../types";
import { resolveToolPath } from "../util/paths";
import { prepareScratch, scratchEnvironment } from "../util/scratch";
import { startBackgroundBash } from "./background";
import { verifyOutputs } from "./outputs";
import type { BashArgs } from "./schema";

const MAX_COLLECT = 2 * 1024 * 1024;
const MAX_HEAD_COLLECT = 1024 * 1024;
const MAX_TAIL_COLLECT = 1024 * 1024;
const SIGTERM_GRACE_MS = 1_500;
const MAX_TIMEOUT_MS = 600_000;
const SANDBOX_TRUNCATION_MARKER = "\n[output truncated]";
const NON_INTERACTIVE_ENV: Record<string, string> = {
  GIT_PAGER: "cat",
  PAGER: "cat",
  GIT_TERMINAL_PROMPT: "0",
  NO_COLOR: "1",
  FORCE_COLOR: "0",
  TERM: "dumb",
  DEBIAN_FRONTEND: "noninteractive",
  NPM_CONFIG_UPDATE_NOTIFIER: "false",
  PIP_DISABLE_PIP_VERSION_CHECK: "1",
};

type BashContext = {
  cwd: string;
  signal: AbortSignal;
  limits: { bashTimeoutMs: number };
  env?: Record<string, string>;
  scratchDir?: string;
  osSandbox?: OsSandboxContext | undefined;
  terminals?: Pick<TerminalManager, "settings">;
  logDir?: string;
  reportOutput?(text: string): void;
  secrets?: readonly string[];
  providerProtection?: ToolContext["providerProtection"];
};

export type BashSandboxDeps = {
  detect: () => SandboxDetection;
  run: (options: RunSandboxOptions) => Promise<RunSandboxResult>;
};

type BashData = {
  kind: "terminal";
  command: string;
  exitCode: number | null;
  output: string;
  truncated: boolean;
  timedOut: boolean;
  aborted: boolean;
  sandboxed: boolean;
  durationMs: number;
  resourceError?: string;
};

const defaultSandboxDeps: BashSandboxDeps = {
  detect: detectSandbox,
  run: runSandboxed,
};

interface OutputCollector {
  headBytes: number;
  headChunks: Uint8Array[];
  tailBytes: number;
  tailChunks: Uint8Array[];
  omittedBytes: number;
  truncated: boolean;
}

function createCollector(): OutputCollector {
  return {
    headBytes: 0,
    headChunks: [],
    tailBytes: 0,
    tailChunks: [],
    omittedBytes: 0,
    truncated: false,
  };
}

function finalizeCollector(state: OutputCollector): string {
  const decoder = new TextDecoder();
  if (!state.truncated) {
    return decoder.decode(Buffer.concat(state.headChunks));
  }
  const head = decoder.decode(Buffer.concat(state.headChunks));
  const tail = decoder.decode(Buffer.concat(state.tailChunks));
  const omittedKb = Math.max(1, Math.round(state.omittedBytes / 1024));
  return `${head}\n[... ${omittedKb} KiB of middle output omitted; tail preserved below ...]\n${tail}`;
}

/** Keeps both the first 1 MiB (head) and rolling last 1 MiB (tail) so late errors are never lost. */
async function collect(
  stream: ReadableStream<Uint8Array>,
  state: OutputCollector,
  log: ProcessOutputLog | undefined,
  channel: "stdout" | "stderr",
): Promise<void> {
  const decoder = new TextDecoder();
  for await (const chunk of stream) {
    await log?.write(decoder.decode(chunk, { stream: true }), channel);
    let rest: Uint8Array = chunk;
    if (!state.truncated && state.headBytes < MAX_HEAD_COLLECT) {
      const take = Math.min(rest.length, MAX_HEAD_COLLECT - state.headBytes);
      state.headChunks.push(rest.subarray(0, take));
      state.headBytes += take;
      rest = rest.subarray(take);
      if (rest.length === 0) continue;
    }
    if (!state.truncated && state.headBytes + state.tailBytes + rest.length <= MAX_COLLECT) {
      state.headChunks.push(rest);
      state.headBytes += rest.length;
      continue;
    }
    state.truncated = true;
    if (rest.length >= MAX_TAIL_COLLECT) {
      state.omittedBytes += state.tailBytes + (rest.length - MAX_TAIL_COLLECT);
      state.tailChunks = [rest.subarray(rest.length - MAX_TAIL_COLLECT)];
      state.tailBytes = MAX_TAIL_COLLECT;
      continue;
    }
    state.tailChunks.push(rest);
    state.tailBytes += rest.length;
    while (state.tailBytes > MAX_TAIL_COLLECT && state.tailChunks.length > 0) {
      const oldest = state.tailChunks[0];
      if (!oldest) break;
      const excess = state.tailBytes - MAX_TAIL_COLLECT;
      if (oldest.length <= excess) {
        state.tailChunks.shift();
        state.tailBytes -= oldest.length;
        state.omittedBytes += oldest.length;
      } else {
        state.tailChunks[0] = oldest.subarray(excess);
        state.tailBytes -= excess;
        state.omittedBytes += excess;
      }
    }
  }
  await log?.write(decoder.decode(), channel);
}

function terminateGracefully(pid: number, isolated: boolean): ReturnType<typeof setTimeout> {
  killProcessTree(pid, "SIGTERM", isolated);
  const timer = setTimeout(() => {
    killProcessTree(pid, "SIGKILL", isolated);
  }, SIGTERM_GRACE_MS);
  timer.unref?.();
  return timer;
}

function normalizeOutput(text: string, exitCode: number | null): string {
  return cleanTerminalStreamText(text, exitCode);
}

function resultFor(data: BashData, timeoutMs: number): ToolResult {
  const after = ` after ${seconds(data.durationMs)}`;
  const trailer = `${data.truncated ? "[output truncated at 2MB]\n" : ""}[exit ${data.exitCode ?? "none"}, ${seconds(data.durationMs)}]`;
  if (data.resourceError) {
    return { ok: false, output: data.output, trailer, error: data.resourceError, data };
  }
  if (data.aborted) {
    return {
      ok: false,
      output: data.output,
      trailer,
      error: `Command aborted${after}`,
      data,
    };
  }
  if (data.timedOut) {
    return {
      ok: false,
      output: data.output,
      trailer,
      error: `Command timed out after ${timeoutMs}ms`,
      data,
    };
  }
  if (data.exitCode !== 0) {
    return {
      ok: false,
      output: data.output,
      trailer,
      error: `Command exited with code ${data.exitCode}${after}`,
      data,
    };
  }
  return {
    ok: true,
    output: data.output,
    trailer,
    data,
  };
}

async function runBashSandboxed(
  args: BashArgs,
  cwd: string,
  timeoutMs: number,
  signal: AbortSignal,
  policy: OsSandboxContext,
  deps: BashSandboxDeps,
  resourceLimits: TerminalResourceLimits,
  log: ProcessOutputLog | undefined,
  temporaryDirectory?: string,
  environment?: Record<string, string>,
  requestedShell?: string,
): Promise<ToolResult> {
  const detection = deps.detect();
  const started = performance.now();
  const data: BashData = {
    kind: "terminal",
    command: args.command,
    exitCode: null,
    output: "",
    truncated: false,
    timedOut: false,
    aborted: false,
    sandboxed: false,
    durationMs: 0,
  };

  if (detection.kind === "none") {
    return {
      ok: false,
      output: "",
      error: `OS sandbox unavailable: ${detection.reason}`,
      data,
    };
  }

  const controller = new AbortController();
  let timedOut = false;
  const abort = (): void => controller.abort();
  if (signal.aborted) abort();
  else signal.addEventListener("abort", abort, { once: true });
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, timeoutMs);

  let result: RunSandboxResult;
  try {
    result = await deps.run({
      workspaceRoot: policy.workspaceRoot,
      cwd,
      allowNetwork: policy.allowNetwork,
      envAllowlist: policy.envAllowlist,
      ...(temporaryDirectory ? { temporaryDirectory } : {}),
      environment: { ...NON_INTERACTIVE_ENV, ...(environment ?? {}) },
      ...(policy.writablePaths ? { writablePaths: policy.writablePaths } : {}),
      ...(policy.readOnlyPaths ? { readOnlyPaths: policy.readOnlyPaths } : {}),
      ...(policy.readDeniedPaths ? { readDeniedPaths: policy.readDeniedPaths } : {}),
      command: requestedShell && requestedShell.length > 0 ? requestedShell : "bash",
      args: ["-lc", args.command],
      signal: controller.signal,
      detection,
      resourceLimits,
      ...(log
        ? { onOutput: (text: string, channel: "stdout" | "stderr") => log.write(text, channel) }
        : {}),
    });
  } finally {
    clearTimeout(timer);
    signal.removeEventListener("abort", abort);
  }

  if (!result.supported) {
    return {
      ok: false,
      output: "",
      error: `OS sandbox failed to start: ${result.reason ?? "unknown error"}`,
      data,
    };
  }

  const truncated = result.output.endsWith(SANDBOX_TRUNCATION_MARKER);
  const raw = truncated ? result.output.slice(0, -SANDBOX_TRUNCATION_MARKER.length) : result.output;
  data.truncated = truncated;
  data.timedOut = timedOut;
  data.aborted = signal.aborted;
  data.exitCode = data.aborted ? 130 : timedOut ? 124 : result.exitCode;
  data.output = normalizeOutput(raw, data.exitCode);
  data.sandboxed = true;
  data.durationMs = Math.round(performance.now() - started);
  if (result.resourceError) data.resourceError = result.resourceError;
  return { ...resultFor(data, timeoutMs), ...(log ? { fullOutputPath: log.path } : {}) };
}

export async function runBash(
  args: BashArgs,
  context: BashContext,
  deps: BashSandboxDeps = defaultSandboxDeps,
): Promise<ToolResult> {
  const finish = (result: ToolResult): ToolResult => {
    const protection = context.providerProtection;
    if (!protection) return result;
    if (isObject(result.data) && result.data.truncated === true)
      result = {
        ...result,
        output: PROTECTED_OUTPUT_TRUNCATED,
        data: { ...result.data, output: PROTECTED_OUTPUT_TRUNCATED },
      };
    return protection.vault.protect(result);
  };
  const cwd = resolveToolPath(context.cwd, args.cwd ?? ".");
  try {
    const info = await stat(cwd);
    if (!info.isDirectory()) {
      return { ok: false, output: "", error: `Not a directory: ${args.cwd ?? "."}` };
    }
  } catch {
    return { ok: false, output: "", error: `Working directory not found: ${args.cwd ?? "."}` };
  }

  const timeoutMs = Math.min(args.timeoutMs ?? context.limits.bashTimeoutMs, MAX_TIMEOUT_MS);
  await prepareScratch(context.scratchDir);
  const resourceLimits = context.terminals?.settings.limits ?? DEFAULT_TERMINAL_SETTINGS.limits;
  const log = context.logDir
    ? await ProcessOutputLog.open(
        context.logDir,
        context.secrets,
        context.reportOutput,
        context.providerProtection
          ? (text) => context.providerProtection?.vault.protect(text) ?? text
          : undefined,
      )
    : undefined;
  const customShell = context.terminals?.settings.shell;
  const requestedShell = customShell ?? defaultTerminalShell();
  const shell = resolveShell(requestedShell) ?? requestedShell;
  if (context.osSandbox?.enabled) {
    try {
      return finish(
        await runBashSandboxed(
          args,
          cwd,
          timeoutMs,
          context.signal,
          context.osSandbox,
          deps,
          resourceLimits,
          log,
          context.scratchDir,
          context.env,
          process.platform === "win32" || !customShell ? undefined : shell,
        ),
      );
    } finally {
      await log?.close();
    }
  }

  const setsid = process.platform === "win32" ? null : Bun.which("setsid");
  const execution = shellCommand(shell, args.command);
  const started = performance.now();
  const scope = createProcessScope();
  const spawn = () =>
    Bun.spawn({
      ...execution,
      cmd: withResourceLimits(
        setsid === null ? execution.cmd : [setsid, ...execution.cmd],
        resourceLimits,
      ),
      cwd,
      env: {
        ...(context.env ?? process.env),
        ...NON_INTERACTIVE_ENV,
        ...(context.env ?? {}),
        ...scratchEnvironment(context.scratchDir),
        LIQUID: "1",
        FLECTEN: "1",
        ...scope.environment,
      },
      stdout: "pipe",
      stderr: "pipe",
    });
  let proc: ReturnType<typeof spawn>;
  try {
    proc = spawn();
    scope.attach(proc.pid);
  } catch (error) {
    await log?.close();
    throw error;
  }
  const isolated = setsid !== null;
  let resourceError: string | undefined;
  const monitor = new ResourceMonitor(
    () => ({ pid: proc.pid, isolated }),
    resourceLimits,
    (message) => {
      resourceError = message;
      killProcessTree(proc.pid, "SIGKILL", isolated);
    },
  );
  monitor.start(100);
  const exited = proc.exited.then((code) => {
    killProcessTree(proc.pid, "SIGKILL", isolated);
    return code;
  });

  let timedOut = false;
  let aborted = false;
  let killGrace: ReturnType<typeof setTimeout> | undefined;
  const timer = setTimeout(() => {
    timedOut = true;
    killGrace ??= terminateGracefully(proc.pid, isolated);
  }, timeoutMs);
  const abort = () => {
    aborted = true;
    killGrace ??= terminateGracefully(proc.pid, isolated);
  };
  if (context.signal.aborted) abort();
  else context.signal.addEventListener("abort", abort, { once: true });

  const state = createCollector();
  const readers = [
    collect(proc.stdout, state, log, "stdout"),
    collect(proc.stderr, state, log, "stderr"),
  ] as const;
  let exitCode: number;
  try {
    [, , exitCode] = await Promise.all([readers[0], readers[1], exited]);
  } finally {
    clearTimeout(timer);
    if (killGrace) clearTimeout(killGrace);
    monitor.stop();
    context.signal.removeEventListener("abort", abort);
    killProcessTree(proc.pid, "SIGKILL", isolated);
    await Promise.allSettled(readers);
    await log?.close();
  }
  const combined = finalizeCollector(state);

  const finalExitCode = aborted ? 130 : timedOut ? 124 : exitCode;
  const data: BashData = {
    kind: "terminal",
    command: args.command,
    exitCode: finalExitCode,
    output: normalizeOutput(combined, finalExitCode),
    truncated: state.truncated,
    timedOut,
    aborted,
    sandboxed: false,
    durationMs: Math.round(performance.now() - started),
    ...(resourceError ? { resourceError } : {}),
  };

  return finish({ ...resultFor(data, timeoutMs), ...(log ? { fullOutputPath: log.path } : {}) });
}

/** The bash tool: foreground runs between two workspace snapshots, background runs as a job. */
export function runBashTool(args: BashArgs, context: ToolContext): Promise<ToolResult> {
  const cwd = resolveToolPath(context.cwd, args.cwd ?? ".");
  if (args.background) return startBackgroundBash(args, context, cwd);
  return withShellCheckpoint(context, { tool: "bash", command: args.command, cwd }, () =>
    runBash(args, context).then((result) =>
      verifyOutputs(result, args.expectedOutputs, cwd, context),
    ),
  );
}
