import { killProcessTree } from "../../terminal/process-tree";
import type { WorkspaceRegistry } from "../workspaces";

/** `seconds` ends the hold by itself, even when nothing is left to release it. */
function inhibitor(seconds?: number) {
  switch (process.platform) {
    case "linux":
      return [
        "systemd-inhibit",
        "--what=sleep:idle",
        "--mode=block",
        "--who=Flecten",
        "--why=Agents are working",
        "sleep",
        seconds === undefined ? "infinity" : String(seconds),
      ];
    case "darwin":
      return [
        "caffeinate",
        "-i",
        ...(seconds === undefined ? [] : ["-t", String(seconds)]),
        "-w",
        String(process.pid),
      ];
    case "win32":
      return [
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        `Add-Type -Namespace Flecten -Name Power -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint flags);'; [Flecten.Power]::SetThreadExecutionState(2147483649); Wait-Process -Id ${process.pid}`,
      ];
    default:
      return [];
  }
}

function spawn(command: string[]) {
  return Bun.spawn(command, {
    stdin: "ignore",
    stdout: "ignore",
    stderr: "ignore",
    windowsHide: true,
    env: { ...process.env, BUN_FEATURE_FLAG_NO_ORPHANS: "1" },
  });
}

function end(child: Bun.Subprocess | undefined) {
  if (child?.exitCode === null && process.platform === "linux")
    killProcessTree(child.pid, "SIGTERM", false);
  else child?.kill();
}

/**
 * Holds the computer awake for `ms` and returns the release. Undefined when this system
 * offers no way to, or refused.
 */
export async function holdAwake(ms: number): Promise<(() => void) | undefined> {
  const command = inhibitor(Math.ceil(ms / 1000));
  if (!command[0] || !Bun.which(command[0])) return;
  const child = spawn(command);
  // A refusal (no login session, no permission) ends the helper at once.
  if ((await Promise.race([child.exited, Bun.sleep(300)])) !== undefined) return;
  child.unref();
  const timer = setTimeout(() => end(child), ms);
  timer.unref();
  return () => {
    clearTimeout(timer);
    end(child);
  };
}

export function keepAwake(registry: WorkspaceRegistry, signal: AbortSignal) {
  const command = inhibitor();
  if (!command[0] || !Bun.which(command[0])) return;
  let child: Bun.Subprocess | undefined;
  let release: ReturnType<typeof setTimeout>;
  function stop() {
    clearTimeout(release);
    end(child);
    child = undefined;
  }
  async function check() {
    if (!(await registry.busy()) || signal.aborted) return;
    clearTimeout(release);
    release = setTimeout(stop, 60000);
    if (child && child.exitCode === null) return;
    child = spawn(command);
  }
  const timer = setInterval(check, 30000);
  void check();
  signal.addEventListener(
    "abort",
    () => {
      clearInterval(timer);
      stop();
    },
    { once: true },
  );
}
