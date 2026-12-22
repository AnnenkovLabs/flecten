import { execFile } from "node:child_process";
import { rm } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import packageJson from "../../../package.json";
import { copyAppImageRuntime } from "../../../shell/appimage-runtime";
import { atomicWrite } from "../../util/atomic";
import { runtimeCommand } from "../runtime-process";

function systemdArg(arg: string) {
  return JSON.stringify(arg.replaceAll("%", "%%").replaceAll("$", "$$"));
}

function xml(arg: string) {
  return arg.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

export async function background(
  profile: string,
  enabled: boolean,
  signal: AbortSignal,
  uiDir = process.env.FLECTEN_UI_DIR,
) {
  const runtime = join(profile, "runtime");
  const binary = join(runtime, "flecten-agent");
  const ui = join(runtime, "ui");
  const appImage = process.platform === "linux" && !!process.env.APPIMAGE;
  const args = [
    ...(appImage ? [binary] : runtimeCommand()),
    "host",
    "start",
    "--profile",
    profile,
    "--retain",
    "always",
    "--service",
  ];
  const exec = (name: string, ...args: string[]) =>
    promisify(execFile)(name, args, { signal, timeout: 15000, windowsHide: true });
  if (process.platform === "win32") {
    const task = "Flecten\\flectend";
    if (enabled) {
      const command = args.map((arg) => `"${arg}"`).join(" ");
      await exec("schtasks", "/Create", "/SC", "ONLOGON", "/TN", task, "/TR", command, "/F");
      await exec("schtasks", "/Run", "/TN", task);
    } else await exec("schtasks", "/Delete", "/TN", task, "/F");
  } else if (process.platform === "darwin") {
    const domain = `gui/${process.getuid?.()}`;
    const label = "dev.flecten.flectend";
    const path = join(homedir(), "Library/LaunchAgents", `${label}.plist`);
    if (enabled) {
      const plist = `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>${label}</string>
<key>ProgramArguments</key><array>${args.map((arg) => `<string>${xml(arg)}</string>`).join("")}</array>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><true/>
</dict></plist>
`;
      await atomicWrite(path, plist, 0o600, signal);
      await exec("launchctl", "bootstrap", domain, path);
    } else {
      await rm(path, { force: true });
      // Bootout terminates this process. Let the PATCH response leave first.
      return () =>
        promisify(execFile)("launchctl", ["bootout", `${domain}/${label}`], {
          signal: AbortSignal.timeout(15000),
        });
    }
  } else {
    const unit = "flectend.service";
    const path = join(homedir(), ".config/systemd/user", unit);
    if (enabled) {
      let environment = "";
      if (appImage) {
        await copyAppImageRuntime(profile, process.execPath, uiDir, packageJson.version, signal);
        const assignment = `FLECTEN_UI_DIR=${ui.replaceAll("%", "%%")}`;
        environment = `Environment=${JSON.stringify(assignment)}\n`;
      }
      const content = `[Unit]
Description=Flecten
[Service]
${environment}ExecStart=${args.map(systemdArg).join(" ")}
Restart=on-failure
[Install]
WantedBy=default.target
`;
      await atomicWrite(path, content, 0o600, signal);
      await exec("systemctl", "--user", "daemon-reload");
      await exec("systemctl", "--user", "enable", "--now", unit);
    } else {
      await exec("systemctl", "--user", "disable", unit);
      await rm(path, { force: true });
      await exec("systemctl", "--user", "daemon-reload");
      if (appImage || (process.platform === "linux" && process.execPath === binary))
        await rm(runtime, { recursive: true, force: true });
    }
  }
}
