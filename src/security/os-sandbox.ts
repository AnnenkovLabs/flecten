import { existsSync, readFileSync, realpathSync, statSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { createProcessScope } from "../terminal/process-scope";
import { killProcessTree } from "../terminal/process-tree";
import { ResourceMonitor, withResourceLimits } from "../terminal/resources";
import type { TerminalResourceLimits } from "../terminal/settings";
import { canonicalPath } from "../util/canonical-path";
import { buildIsolatedBubblewrapArgs, isolatedDeniedPaths } from "./isolated-sandbox";
import { createOutputState, finalizeOutput, startSandboxCollector } from "./os-sandbox-output";
import { bubblewrapProtectionArgs, sandboxProtection } from "./sandbox-protection";

const SANDBOX_EXEC = "/usr/bin/sandbox-exec";
const DEFAULT_TIMEOUT_MS = 120_000;
const SIGTERM_GRACE_MS = 1_000;
const POST_EXIT_DRAIN_MS = 500;

const SYSTEM_READ_PATHS = [
  "/System",
  "/Library",
  "/usr/lib",
  "/usr/local",
  "/usr/local/lib",
  "/opt/homebrew",
  "/bin",
  "/sbin",
  "/usr/bin",
  "/usr/sbin",
  "/private/var/db/dyld",
  "/private/etc",
  "/etc",
] as const;

export type SandboxKind = "bubblewrap" | "seatbelt" | "none";

export type SandboxDetection = {
  kind: SandboxKind;
  command?: string;
  reason: string;
};

export type DetectSandboxOptions = {
  platform?: NodeJS.Platform;
  which?: (name: string) => string | null;
  exists?: (path: string) => boolean;
};

export type SandboxPolicy = {
  workspaceRoot: string;
  cwd: string;
  allowNetwork: boolean;
  writablePaths?: string[];
  readOnlyPaths?: string[];
  readDeniedPaths?: string[];
  envAllowlist?: string[];
  temporaryDirectory?: string;
  /** Hide the home folder and keep every listed root read-only; only `workspaceRoot` is writable. */
  isolated?: boolean;
};

export type SandboxCommandOptions = SandboxPolicy & {
  command: string;
  args: string[];
};

export type RunSandboxOptions = SandboxCommandOptions & {
  environment?: Record<string, string>;
  timeoutMs?: number;
  signal?: AbortSignal;
  detection?: SandboxDetection;
  resourceLimits?: TerminalResourceLimits;
  onOutput?(text: string, channel: "stdout" | "stderr"): Promise<void>;
};

export type RunSandboxResult = {
  supported: boolean;
  exitCode: number | null;
  output: string;
  timedOut?: boolean;
  reason?: string;
  resourceError?: string;
};

export function detectSandbox(options: DetectSandboxOptions = {}): SandboxDetection {
  const platform = options.platform ?? process.platform;
  const which = options.which ?? ((name: string) => Bun.which(name));
  const exists = options.exists ?? existsSync;

  if (platform === "linux") {
    const command = which("bwrap");
    if (command !== null) {
      return { kind: "bubblewrap", command, reason: `bwrap found: ${command}.` };
    }
    return { kind: "none", reason: "bwrap not found; OS sandbox unavailable." };
  }

  if (platform === "darwin") {
    if (exists(SANDBOX_EXEC)) {
      return {
        kind: "seatbelt",
        command: SANDBOX_EXEC,
        reason: `sandbox-exec found: ${SANDBOX_EXEC}.`,
      };
    }
    return {
      kind: "none",
      reason: `${SANDBOX_EXEC} not found; OS sandbox unavailable.`,
    };
  }

  return {
    kind: "none",
    reason: `OS sandbox is not supported on ${platform}.`,
  };
}

function gitWorktreeDirs(workspaceRoot: string): string[] {
  const dotGit = join(workspaceRoot, ".git");
  try {
    if (!statSync(dotGit).isFile()) return [];
    const raw = readFileSync(dotGit, "utf8").trim();
    if (!raw.startsWith("gitdir:")) return [];
    const gitDir = resolve(workspaceRoot, raw.slice("gitdir:".length).trim());
    const dirs = [gitDir, canonicalPath(gitDir)];
    const commondirFile = join(gitDir, "commondir");
    if (existsSync(commondirFile)) {
      const common = resolve(gitDir, readFileSync(commondirFile, "utf8").trim());
      dirs.push(common, canonicalPath(common));
    } else if (basename(dirname(gitDir)) === "worktrees") {
      const common = dirname(dirname(gitDir));
      dirs.push(common, canonicalPath(common));
    }
    return dirs;
  } catch {
    return [];
  }
}

export function buildBubblewrapArgs(options: SandboxCommandOptions): string[] {
  if (options.isolated) return buildIsolatedBubblewrapArgs(options);
  // envAllowlist is applied to Bun.spawn's env: bwrap inherits a sanitized
  // environment, so values never appear in argv or the process list.
  const hostTmpWritable = (options.writablePaths ?? []).includes("/tmp");
  // A line's commands: the whole filesystem is writable, then the critical places are bound back.
  const wide = (options.writablePaths ?? []).includes("/");
  const args = [
    wide ? "--bind" : "--ro-bind",
    "/",
    "/",
    ...(hostTmpWritable
      ? ["--bind", "/tmp", "/tmp"]
      : options.temporaryDirectory
        ? ["--bind", options.temporaryDirectory, "/tmp"]
        : ["--tmpfs", "/tmp"]),
  ];

  const workspaceRoot = options.workspaceRoot;
  if (workspaceRoot.length > 0 && workspaceRoot !== "/tmp") {
    args.push("--bind", workspaceRoot, workspaceRoot);
  }
  for (const path of uniquePaths(options.writablePaths ?? [])) {
    if (path === "/" || path === "/tmp" || path === workspaceRoot || !existsSync(path)) continue;
    args.push("--bind", path, path);
  }
  const boundReadOnly = new Set<string>();
  for (const path of uniquePaths(options.readOnlyPaths ?? [])) {
    if (!existsSync(path)) continue;
    const target = realpathSync(path);
    if (target === "/tmp" || boundReadOnly.has(target)) continue;
    boundReadOnly.add(target);
    args.push("--ro-bind", target, target);
  }
  // Temporary places inside a read-only area, such as /var/tmp, stay writable.
  args.push(...bubblewrapProtectionArgs(options, wide ? (options.writablePaths ?? []) : []));

  args.push("--proc", "/proc", "--dev", "/dev");
  if (!options.allowNetwork) args.push("--unshare-net");
  args.push("--chdir", options.cwd, "--die-with-parent", "--", options.command, ...options.args);
  return args;
}

export function buildSeatbeltProfile(policy: SandboxPolicy): string {
  const writable = uniquePaths(
    [
      policy.workspaceRoot,
      ...(policy.writablePaths ?? []),
      ...(policy.temporaryDirectory ? [policy.temporaryDirectory] : []),
    ].flatMap((path) => [path, canonicalPath(path)]),
  );
  const protection = sandboxProtection(policy);
  const readOnly = protection.readOnly;
  const readable = uniquePaths([
    ...SYSTEM_READ_PATHS,
    "/tmp",
    "/private/tmp",
    policy.workspaceRoot,
    ...gitWorktreeDirs(policy.workspaceRoot),
    ...writable,
    ...readOnly,
  ]);

  // ponytail: Seatbelt profile is deliberately small. It has no CPU, memory,
  // process-count limits and no hostname filtering. Extend it only with tests
  // on a real macOS host because rule precedence is not a stable public contract.
  const lines = [
    "(version 1)",
    "(deny default)",
    "",
    "(allow process-exec)",
    "(allow process-fork)",
    "(allow signal (target self))",
    "(allow sysctl-read)",
    "(allow mach-lookup)",
    "",
    "(allow file-read*",
    '  (literal "/")',
    ...readable.map((path) => `  (subpath ${JSON.stringify(path)})`),
    '  (literal "/dev/null")',
    '  (literal "/dev/urandom")',
    '  (literal "/dev/random")',
    '  (literal "/dev/tty")',
    '  (literal "/private/var/select/sh")',
    ")",
    "",
    "(allow file-write*",
    '  (literal "/dev/null")',
    '  (literal "/dev/tty")',
    '  (subpath "/tmp")',
    '  (subpath "/private/tmp")',
    ...writable.map((path) => `  (subpath ${JSON.stringify(path)})`),
    ")",
  ];

  // The last matching rule wins, and the writable desk sits inside a read-only root. Everything
  // else is already closed by the default deny, so an isolated view needs no second one.
  if (readOnly.length > 0 && !policy.isolated) {
    lines.push(
      "",
      "(deny file-write*",
      ...readOnly.map((path) => `  (subpath ${JSON.stringify(path)})`),
      ")",
    );
    if (writable.includes("/")) {
      // Wide writes: the folders listed as writable are the exceptions inside the read-only places.
      const carved = writable.filter((path) => path !== "/");
      lines.push(
        "",
        "(allow file-write*",
        ...carved.map((path) => `  (subpath ${JSON.stringify(path)})`),
        ")",
      );
      const guarded = readOnly.filter((path) => carved.some((root) => path.startsWith(`${root}/`)));
      if (guarded.length)
        lines.push(
          "",
          "(deny file-write*",
          ...guarded.map((path) => `  (subpath ${JSON.stringify(path)})`),
          ")",
        );
    }
  }
  const readDenied = uniquePaths([
    ...protection.readDenied,
    ...(policy.isolated ? isolatedDeniedPaths(policy).map(canonicalPath) : []),
  ]);
  if (readDenied.length > 0)
    lines.push(
      "",
      "(deny file-read*",
      ...readDenied.map((path) => `  (subpath ${JSON.stringify(path)})`),
      ")",
    );

  lines.push("", policy.allowNetwork ? "(allow network*)" : "(deny network*)");
  return `${lines.join("\n")}\n`;
}

export async function runSandboxed(options: RunSandboxOptions): Promise<RunSandboxResult> {
  const detection = options.detection ?? detectSandbox();
  if (detection.kind === "none") {
    return { supported: false, exitCode: null, output: "", reason: detection.reason };
  }

  if (options.signal?.aborted) {
    return { supported: true, exitCode: 130, output: "", reason: "Command aborted." };
  }

  const command =
    detection.kind === "bubblewrap"
      ? [detection.command ?? "bwrap", ...buildBubblewrapArgs(options)]
      : [
          detection.command ?? SANDBOX_EXEC,
          "-p",
          buildSeatbeltProfile(options),
          options.command,
          ...options.args,
        ];

  const scope = createProcessScope();
  const spawn = () =>
    Bun.spawn({
      cmd: options.resourceLimits ? withResourceLimits(command, options.resourceLimits) : command,
      cwd: options.cwd,
      env: {
        ...allowlistedEnv(options.envAllowlist ?? [], options.environment),
        PWD: options.cwd,
        ...(options.temporaryDirectory
          ? {
              TMPDIR:
                detection.kind === "bubblewrap" && !(options.writablePaths ?? []).includes("/tmp")
                  ? "/tmp"
                  : options.temporaryDirectory,
              FLECTEN_SCRATCH: options.temporaryDirectory,
            }
          : {}),
        ...scope.environment,
      },
      stdin: "ignore",
      stdout: "pipe",
      stderr: "pipe",
      detached: true,
    });

  let proc: ReturnType<typeof spawn>;
  try {
    proc = spawn();
    scope.attach(proc.pid);
  } catch (cause) {
    return {
      supported: false,
      exitCode: null,
      output: "",
      reason: `Failed to start ${detection.kind}: ${errorMessage(cause)}.`,
    };
  }

  let timedOut = false;
  let aborted = false;
  let killGrace: ReturnType<typeof setTimeout> | undefined;
  const kill = (): void => {
    killProcessTree(proc.pid, "SIGKILL", true);
  };
  const terminate = (): void => {
    killProcessTree(proc.pid, "SIGTERM", true);
    killGrace ??= setTimeout(() => {
      kill();
    }, SIGTERM_GRACE_MS);
    killGrace.unref?.();
  };
  let resourceError: string | undefined;
  const monitor = options.resourceLimits
    ? new ResourceMonitor(
        () => ({ pid: proc.pid, isolated: true }),
        options.resourceLimits,
        (message) => {
          resourceError = message;
          kill();
        },
      )
    : undefined;
  monitor?.start(100);
  const timeoutMs = Math.max(1, options.timeoutMs ?? DEFAULT_TIMEOUT_MS);
  const timer = setTimeout(() => {
    timedOut = true;
    terminate();
  }, timeoutMs);
  const abort = (): void => {
    aborted = true;
    terminate();
  };
  options.signal?.addEventListener("abort", abort, { once: true });
  if (options.signal?.aborted) abort();

  const state = createOutputState();
  let code: number;
  const stdoutReader = startSandboxCollector(proc.stdout, state, "stdout", options.onOutput);
  const stderrReader = startSandboxCollector(proc.stderr, state, "stderr", options.onOutput);
  const readers = [stdoutReader.done, stderrReader.done] as const;
  try {
    code = await proc.exited;
    kill();
    const drained = await Promise.race([
      Promise.all(readers).then(() => true),
      Bun.sleep(POST_EXIT_DRAIN_MS).then(() => false),
    ]);
    if (!drained) {
      kill();
      stdoutReader.cancel();
      stderrReader.cancel();
    }
  } finally {
    clearTimeout(timer);
    if (killGrace) clearTimeout(killGrace);
    monitor?.stop();
    options.signal?.removeEventListener("abort", abort);
    kill();
    stdoutReader.cancel();
    stderrReader.cancel();
    await Promise.race([Promise.allSettled(readers), Bun.sleep(200)]);
  }
  let output = finalizeOutput(state).trimEnd();
  if (state.truncated) output += "\n[output truncated]";

  if (resourceError) return { supported: true, exitCode: code, output, resourceError };

  if (aborted) {
    return { supported: true, exitCode: 130, output, reason: "Command aborted." };
  }
  if (timedOut) {
    return {
      supported: true,
      exitCode: 124,
      timedOut: true,
      output,
      reason: `Command timed out after ${timeoutMs}ms.`,
    };
  }
  return { supported: true, exitCode: code, output };
}

function uniquePaths(paths: readonly string[]): string[] {
  return [...new Set(paths.filter((path) => path.length > 0))];
}

function allowlistedEnv(
  names: readonly string[],
  explicit: Record<string, string> = {},
): Record<string, string> {
  const env: Record<string, string> = {};
  for (const name of names) {
    const value = process.env[name];
    if (value !== undefined) env[name] = value;
  }
  for (const [name, value] of Object.entries(explicit)) {
    env[name] = value;
  }
  return env;
}

function errorMessage(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause);
}
