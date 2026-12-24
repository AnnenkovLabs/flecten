import { win32 } from "node:path";
import { z } from "zod";
import { oneLine } from "../util/text";
import type { NativeProcess } from "./native-processes";
import type { ProcessUsage } from "./process-tree";

const QUERY_TIMEOUT_MS = 15_000;
const MAX_QUERY_ATTEMPTS = 2;
const MAX_STDERR_CHARS = 240;
const processId = z.number().int().min(0).max(0xffff_ffff);
const snapshotSchema = z.object({
  Processes: z.array(
    z.object({
      ProcessId: processId.positive(),
      ParentProcessId: processId,
      WorkingSetSize: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER),
    }),
  ),
  Ports: z.array(
    z.object({
      OwningProcess: processId,
      LocalPort: z.number().int().min(1).max(65535),
    }),
  ),
});

export interface WindowsProcessSnapshot {
  processes: NativeProcess[];
  ports: Array<{ pid: number; port: number }>;
}

export interface WindowsCommandResult {
  stdout: string;
  stderr: string;
  exitCode: number;
  timedOut: boolean;
}

export type WindowsQueryRunner = (
  command: string[],
  timeoutMs: number,
) => Promise<WindowsCommandResult>;

// CIM exposes typed numeric fields without parsing localized tasklist/netstat text.
// MSFT_NetTCPConnection State=2 is LISTEN; UDP endpoints have no listen state.
const QUERY = `
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}
$processes = @(
  foreach ($p in @(Get-CimInstance -ClassName Win32_Process -Property ProcessId,ParentProcessId,WorkingSetSize -Filter 'ProcessId > 0')) {
    if ($null -ne $p) {
      [pscustomobject]@{ ProcessId = [long]$p.ProcessId; ParentProcessId = [long]$p.ParentProcessId; WorkingSetSize = [long]$p.WorkingSetSize }
    }
  }
)
$ports = @(
  foreach ($c in @(Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_NetTCPConnection -Property OwningProcess,LocalPort,State -Filter 'State = 2 AND LocalPort > 0')) {
    if ($null -ne $c) {
      [pscustomobject]@{ OwningProcess = [long]$c.OwningProcess; LocalPort = [int]$c.LocalPort }
    }
  }
  foreach ($u in @(Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_NetUDPEndpoint -Property OwningProcess,LocalPort -Filter 'LocalPort > 0')) {
    if ($null -ne $u) {
      [pscustomobject]@{ OwningProcess = [long]$u.OwningProcess; LocalPort = [int]$u.LocalPort }
    }
  }
)
[pscustomobject]@{ Processes = $processes; Ports = $ports } | ConvertTo-Json -Depth 4 -Compress
`;

export function windowsSnapshotCommand(
  systemRoot = process.env.SystemRoot ?? process.env.WINDIR,
): string[] {
  const executable = systemRoot
    ? win32.join(systemRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe")
    : "powershell.exe";
  // -InputFormat None prevents Windows PowerShell 5.1 from hanging on redirected/consoleless stdin.
  return [
    executable,
    "-NoLogo",
    "-NoProfile",
    "-NonInteractive",
    "-InputFormat",
    "None",
    "-Command",
    QUERY,
  ];
}

export function parseWindowsSnapshot(output: string): WindowsProcessSnapshot {
  const parsed = snapshotSchema.parse(JSON.parse(output.trim()));
  return {
    processes: parsed.Processes.map((entry) => ({
      pid: entry.ProcessId,
      ppid: entry.ParentProcessId,
      // Windows session IDs identify logon sessions, not POSIX process groups.
      sid: 0,
      memoryBytes: entry.WorkingSetSize,
    })),
    ports: parsed.Ports.map((entry) => ({ pid: entry.OwningProcess, port: entry.LocalPort })),
  };
}

export function windowsProcessUsage(
  snapshot: WindowsProcessSnapshot,
  pids: readonly number[],
): ProcessUsage {
  const selected = new Set(pids);
  const processes = snapshot.processes.filter((entry) => selected.has(entry.pid));
  return {
    count: processes.length,
    memoryBytes: processes.reduce((sum, entry) => sum + entry.memoryBytes, 0),
    ports: [
      ...new Set(
        snapshot.ports.filter((entry) => selected.has(entry.pid)).map((entry) => entry.port),
      ),
    ],
  };
}

function formatQueryError(result: WindowsCommandResult, timeoutMs: number): Error {
  if (result.timedOut) {
    return new Error(`Windows resource query timed out after ${timeoutMs} ms`);
  }
  const detail = oneLine(result.stderr).slice(0, MAX_STDERR_CHARS);
  return new Error(
    detail.length > 0
      ? `Windows resource query failed (${result.exitCode}): ${detail}`
      : `Windows resource query failed (${result.exitCode})`,
  );
}

export function windowsProcessSnapshotSync(): WindowsProcessSnapshot {
  const result = Bun.spawnSync(windowsSnapshotCommand(), {
    stdin: "ignore",
    stdout: "pipe",
    stderr: "pipe",
    timeout: QUERY_TIMEOUT_MS,
    windowsHide: true,
  });
  if (!result.success) {
    throw formatQueryError(
      {
        stdout: result.stdout.toString(),
        stderr: result.stderr.toString(),
        exitCode: result.exitCode ?? -1,
        timedOut: result.signalCode === "SIGTERM" || result.exitCode === 143,
      },
      QUERY_TIMEOUT_MS,
    );
  }
  return parseWindowsSnapshot(result.stdout.toString());
}

async function runWindowsCommand(
  command: string[],
  timeoutMs: number,
): Promise<WindowsCommandResult> {
  const proc = Bun.spawn({
    cmd: command,
    stdin: "ignore",
    stdout: "pipe",
    stderr: "pipe",
    windowsHide: true,
  });
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    try {
      proc.kill("SIGKILL");
    } catch {}
  }, timeoutMs);
  timer.unref?.();
  try {
    const [stdout, stderr, exitCode] = await Promise.all([
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
      proc.exited,
    ]);
    return { stdout, stderr, exitCode, timedOut };
  } finally {
    clearTimeout(timer);
  }
}

export async function queryWindowsSnapshot(
  runner: WindowsQueryRunner = runWindowsCommand,
  timeoutMs = QUERY_TIMEOUT_MS,
): Promise<WindowsProcessSnapshot> {
  const command = windowsSnapshotCommand();
  for (let attempt = 1; attempt <= MAX_QUERY_ATTEMPTS; attempt += 1) {
    const result = await runner(command, timeoutMs);
    if (!result.timedOut && result.exitCode === 0) {
      return parseWindowsSnapshot(result.stdout);
    }
    if (!result.timedOut || attempt === MAX_QUERY_ATTEMPTS) {
      throw formatQueryError(result, timeoutMs);
    }
  }
  throw new Error(`Windows resource query timed out after ${timeoutMs} ms`);
}

let pending: Promise<WindowsProcessSnapshot> | undefined;

/** Concurrent task monitors share one bounded query, without blocking the sidecar. */
export function windowsProcessSnapshot(): Promise<WindowsProcessSnapshot> {
  if (pending) return pending;
  pending = queryWindowsSnapshot().finally(() => {
    pending = undefined;
  });
  return pending;
}
