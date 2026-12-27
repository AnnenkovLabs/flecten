import { execFile } from "node:child_process";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

const HANDLER = "flecten-link.desktop";
const SCHEME = "x-scheme-handler/flecten";

/** A path as one argument of `Exec`, by the quoting rules of the desktop entry format. */
function execArgument(path) {
  const quoted = path.replace(/[\\"`$]/g, "\\$&").replaceAll("%", "%%");
  // A value of the file is unescaped once before `Exec` is read.
  return `"${quoted.replaceAll("\\", "\\\\")}"`;
}

/**
 * An AppImage that no tool added to the menu has no desktop file, so nothing opens its links.
 * Writes one that only handles them. Another program that handles them keeps them.
 */
export async function registerLinkHandler({
  appImage,
  dataHome = process.env.XDG_DATA_HOME || join(homedir(), ".local", "share"),
  run = async (args) => (await promisify(execFile)("xdg-mime", args, { timeout: 10_000 })).stdout,
}) {
  const current = (await run(["query", "default", SCHEME])).trim();
  if (current && current !== HANDLER) return false;
  const folder = join(dataHome, "applications");
  const file = join(folder, HANDLER);
  const entry = [
    "[Desktop Entry]",
    "Type=Application",
    "Name=Flecten",
    `Exec=${execArgument(appImage)} %u`,
    "NoDisplay=true",
    `MimeType=${SCHEME};`,
    "",
  ].join("\n");
  if (await readFile(file, "utf8").catch(() => null) !== entry) {
    await mkdir(folder, { recursive: true });
    await writeFile(file, entry);
  }
  if (!current) await run(["default", HANDLER, SCHEME]);
  return true;
}

/** What an AppImage has to see to by itself on Linux, as no installer did it. */
export function prepareAppImage({ app, automated, env = process.env, platform = process.platform }) {
  if (platform !== "linux" || !env.APPIMAGE) return;
  // Its launch script adds the switch where the system refuses user namespaces (Ubuntu 23.10+).
  if (app.commandLine.hasSwitch("no-sandbox"))
    console.warn("[sandbox] The Chromium sandbox is off: this system refuses unprivileged user namespaces, so the AppImage started with --no-sandbox.");
  if (automated || !app.isPackaged) return;
  void registerLinkHandler({ appImage: env.APPIMAGE }).catch((error) => {
    console.error("[links] Could not register flecten:// links:", error.message);
  });
}
