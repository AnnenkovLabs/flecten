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
import { createCollector, finalizeCollector, startCollector } from "./collector";
import { dispatchBashTool } from "./dispatch";
import { verifyOutputs } from "./outputs";
import type { BashArgs, BashCommandArgs } from "./schema";

const SIGTERM_GRACE_MS = 1_500;
const POST_EXIT_DRAIN_MS = 500;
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
  args: BashCommandArgs,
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
      ...(policy.isolated ? { isolated: true } : {}),
      command: requestedShell && requestedShell.length > 0 ? requestedShell : "bash",
      args: ["-lc", args.command],
      timeoutMs,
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
  data.timedOut = timedOut || result.timedOut === true;
  data.aborted = signal.aborted;
  data.exitCode = data.aborted ? 130 : data.timedOut ? 124 : result.exitCode;
  data.output = normalizeOutput(raw, data.exitCode);
  data.sandboxed = true;
  data.durationMs = Math.round(performance.now() - started);
  if (result.resourceError) data.resourceError = result.resourceError;
  return { ...resultFor(data, timeoutMs), ...(log ? { fullOutputPath: log.path } : {}) };
}

export async function runBash(
  args: BashCommandArgs,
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

  const timeoutMs = Math.max(
    1,
    args.timeoutMs !== undefined
      ? Math.min(args.timeoutMs, MAX_TIMEOUT_MS)
      : context.limits.bashTimeoutMs,
  );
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

  if (context.signal.aborted) {
    await log?.close();
    const data: BashData = {
      kind: "terminal",
      command: args.command,
      exitCode: 130,
      output: "",
      truncated: false,
      timedOut: false,
      aborted: true,
      sandboxed: false,
      durationMs: 0,
    };
    return finish({ ...resultFor(data, timeoutMs), ...(log ? { fullOutputPath: log.path } : {}) });
  }

  const setsid = process.platform === "win32" ? null : Bun.which("setsid");
  const detached = setsid === null && process.platform !== "win32";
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
        PWD: cwd,
        ...scratchEnvironment(context.scratchDir),
        LIQUID: "1",
        FLECTEN: "1",
        ...scope.environment,
      },
      stdout: "pipe",
      stderr: "pipe",
      ...(detached ? { detached: true } : {}),
    });
  let proc: ReturnType<typeof spawn>;
  try {
    proc = spawn();
    scope.attach(proc.pid);
  } catch (error) {
    await log?.close();
    throw error;
  }
  const isolated = setsid !== null || detached;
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
  const stdoutReader = startCollector(proc.stdout, state, log, "stdout");
  const stderrReader = startCollector(proc.stderr, state, log, "stderr");
  const readers = [stdoutReader.done, stderrReader.done] as const;
  let exitCode: number;
  try {
    exitCode = await exited;
    const drained = await Promise.race([
      Promise.all(readers).then(() => true),
      Bun.sleep(POST_EXIT_DRAIN_MS).then(() => false),
    ]);
    if (!drained) {
      killProcessTree(proc.pid, "SIGKILL", isolated);
      stdoutReader.cancel();
      stderrReader.cancel();
    }
  } finally {
    clearTimeout(timer);
    if (killGrace) clearTimeout(killGrace);
    monitor.stop();
    context.signal.removeEventListener("abort", abort);
    killProcessTree(proc.pid, "SIGKILL", isolated);
    stdoutReader.cancel();
    stderrReader.cancel();
    await Promise.race([Promise.allSettled(readers), Bun.sleep(200)]);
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

/** Unified bash tool: foreground commands, background jobs, SSH jobs, and interactive PTY tabs. */
export function runBashTool(args: BashArgs, context: ToolContext): Promise<ToolResult> {
  return dispatchBashTool(args, context, (cmdArgs, ctx, cwd) =>
    withShellCheckpoint(ctx, { tool: "bash", command: cmdArgs.command, cwd }, () =>
      runBash(cmdArgs, ctx).then((result) =>
        verifyOutputs(result, cmdArgs.expectedOutputs, cwd, ctx),
      ),
    ),
  );
}
