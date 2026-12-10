import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import {
  buildBubblewrapArgs,
  buildSeatbeltProfile,
  detectSandbox,
  type SandboxCommandOptions,
  type SandboxDetection,
} from "../../security/os-sandbox";
import { defaultTerminalEnvAllowlist } from "../../terminal/settings";
import type { ToolContext } from "../types";
import { scratchEnvironment } from "../util/scratch";

export interface BatchExecSandboxDeps {
  detect: () => SandboxDetection;
  wrap?: (options: SandboxCommandOptions, detection: SandboxDetection) => string[];
}

export type PreparedBatchExecSpawn =
  | { ok: true; cmd: string[]; env: Record<string, string> }
  | { ok: false; error: string };

const defaultSandboxDeps: BatchExecSandboxDeps = {
  detect: detectSandbox,
};

function pickHostEnv(names: readonly string[]): Record<string, string> {
  const env: Record<string, string> = {};
  for (const name of names) {
    const value = process.env[name];
    if (value !== undefined) env[name] = value;
  }
  return env;
}

function fullHostEnv(): Record<string, string> {
  const env: Record<string, string> = {};
  for (const [name, value] of Object.entries(process.env)) {
    if (value !== undefined) env[name] = value;
  }
  return env;
}

function execDirs(): string[] {
  const dirs = [dirname(process.execPath)];
  try {
    const real = dirname(realpathSync(process.execPath));
    if (real !== dirs[0]) dirs.push(real);
  } catch {
    // Keep lexical executable directory if realpath fails.
  }
  return dirs;
}

function defaultWrap(options: SandboxCommandOptions, detection: SandboxDetection): string[] {
  if (detection.kind === "bubblewrap") {
    return [detection.command ?? "bwrap", ...buildBubblewrapArgs(options)];
  }
  return [
    detection.command ?? "/usr/bin/sandbox-exec",
    "-p",
    buildSeatbeltProfile(options),
    options.command,
    ...options.args,
  ];
}

export function buildBatchExecEnv(
  context: Pick<ToolContext, "cwd" | "env" | "sandbox" | "osSandbox" | "scratchDir">,
  extra?: Record<string, string>,
  detection?: SandboxDetection,
): Record<string, string> {
  if (context.osSandbox?.enabled) {
    const policy = context.osSandbox;
    return {
      ...pickHostEnv(policy.envAllowlist),
      ...(context.env ?? {}),
      PWD: context.cwd,
      ...(context.scratchDir
        ? {
            TMPDIR:
              detection?.kind === "bubblewrap" && !(policy.writablePaths ?? []).includes("/tmp")
                ? "/tmp"
                : context.scratchDir,
            FLECTEN_SCRATCH: context.scratchDir,
          }
        : {}),
      ...(extra ?? {}),
    };
  }
  const base =
    context.env !== undefined
      ? { ...context.env }
      : process.env.FLECTEN_BENCHMARK === "1"
        ? fullHostEnv()
        : pickHostEnv(context.sandbox?.envAllowlist ?? defaultTerminalEnvAllowlist());
  return {
    ...base,
    PWD: context.cwd,
    ...scratchEnvironment(context.scratchDir),
    ...(extra ?? {}),
  };
}

export function prepareBatchExecSpawn(
  rawCommand: readonly string[],
  scriptDir: string,
  context: Pick<ToolContext, "cwd" | "env" | "sandbox" | "osSandbox" | "scratchDir">,
  extra?: Record<string, string>,
  deps: BatchExecSandboxDeps = defaultSandboxDeps,
): PreparedBatchExecSpawn {
  const [command, ...args] = rawCommand;
  if (!command) return { ok: false, error: "batch_exec command is empty." };

  const policy = context.osSandbox;
  if (!policy?.enabled) {
    return { ok: true, cmd: [command, ...args], env: buildBatchExecEnv(context, extra) };
  }

  const detection = deps.detect();
  if (detection.kind === "none") {
    return { ok: false, error: `OS sandbox unavailable: ${detection.reason}` };
  }

  const readOnlyPaths = [...new Set([...(policy.readOnlyPaths ?? []), ...execDirs(), scriptDir])];
  const sandboxOptions: SandboxCommandOptions = {
    workspaceRoot: policy.workspaceRoot,
    cwd: context.cwd,
    allowNetwork: policy.allowNetwork,
    envAllowlist: policy.envAllowlist,
    ...(context.scratchDir ? { temporaryDirectory: context.scratchDir } : {}),
    ...(policy.writablePaths ? { writablePaths: policy.writablePaths } : {}),
    readOnlyPaths,
    ...(policy.readDeniedPaths ? { readDeniedPaths: policy.readDeniedPaths } : {}),
    command,
    args,
  };
  const wrap = deps.wrap ?? defaultWrap;
  return {
    ok: true,
    cmd: wrap(sandboxOptions, detection),
    env: buildBatchExecEnv(context, extra, detection),
  };
}
