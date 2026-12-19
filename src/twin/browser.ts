import { existsSync } from "node:fs";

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

export interface BrowserLookup {
  platform?: NodeJS.Platform;
  which?: (name: string) => string | null;
  exists?: (path: string) => boolean;
}

/** A Chromium-based browser already on this machine. Twin never downloads one. */
export function installedBrowser(lookup: BrowserLookup = {}): string | undefined {
  const platform = lookup.platform ?? process.platform;
  const which = lookup.which ?? ((name: string) => Bun.which(name));
  const exists = lookup.exists ?? existsSync;
  if (platform === "darwin") {
    const app = MAC_APPS.find((path) => exists(path));
    if (app) return app;
  }
  for (const name of NAMES) {
    const path = which(name);
    if (path) return path;
  }
  return undefined;
}
