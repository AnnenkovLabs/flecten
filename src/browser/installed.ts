import { existsSync } from "node:fs";
import { win32 } from "node:path";

const NAMES = [
  "google-chrome-stable",
  "google-chrome",
  "chromium",
  "chromium-browser",
  "microsoft-edge-stable",
  "microsoft-edge",
  "brave-browser",
  "brave",
] as const;

const MAC_APPS = [
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
] as const;

const WINDOWS_APPS = [
  "Google\\Chrome\\Application\\chrome.exe",
  "Chromium\\Application\\chrome.exe",
  "Microsoft\\Edge\\Application\\msedge.exe",
  "BraveSoftware\\Brave-Browser\\Application\\brave.exe",
] as const;
const WINDOWS_ROOTS = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] as const;

export interface BrowserLookup {
  platform?: NodeJS.Platform;
  which?: (name: string) => string | null;
  exists?: (path: string) => boolean;
  env?: Record<string, string | undefined>;
}

/** A Chromium-based browser already on this machine. */
export function installedBrowser(lookup: BrowserLookup = {}): string | undefined {
  const platform = lookup.platform ?? process.platform;
  const which = lookup.which ?? ((name: string) => Bun.which(name));
  const exists = lookup.exists ?? existsSync;
  const env = lookup.env ?? process.env;
  if (platform === "darwin") {
    const app = MAC_APPS.find((path) => exists(path));
    if (app) return app;
  }
  if (platform === "win32") {
    for (const name of WINDOWS_APPS) {
      for (const root of WINDOWS_ROOTS) {
        const base = env[root];
        const path = base ? win32.join(base, name) : undefined;
        if (path && exists(path)) return path;
      }
    }
  }
  for (const name of NAMES) {
    const path = which(name);
    if (path) return path;
  }
  return undefined;
}
