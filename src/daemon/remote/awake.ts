import { killProcessTree } from "../../terminal/process-tree";
import type { WorkspaceRegistry } from "../workspaces";

function inhibitor() {
  switch (process.platform) {
    case "linux":
      return [
        "systemd-inhibit",
        "--what=sleep:idle",
        "--mode=block",
        "--who=Flecten",
        "--why=Agents are working",
        "sleep",
        "infinity",
      ];
    case "darwin":
      return ["caffeinate", "-i", "-w", String(process.pid)];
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

export function keepAwake(registry: WorkspaceRegistry, signal: AbortSignal) {
  const command = inhibitor();
  if (!command[0] || !Bun.which(command[0])) return;
  let child: Bun.Subprocess | undefined;
  let release: ReturnType<typeof setTimeout>;
  function stop() {
    clearTimeout(release);
    if (child?.exitCode === null && process.platform === "linux")
      killProcessTree(child.pid, "SIGTERM", false);
    else child?.kill();
    child = undefined;
  }
  async function check() {
    if (!(await registry.busy()) || signal.aborted) return;
    clearTimeout(release);
    release = setTimeout(stop, 60000);
    if (child && child.exitCode === null) return;
    child = Bun.spawn(command, {
      stdin: "ignore",
      stdout: "ignore",
      stderr: "ignore",
      windowsHide: true,
      env: { ...process.env, BUN_FEATURE_FLAG_NO_ORPHANS: "1" },
    });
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
