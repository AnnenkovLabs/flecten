import { join } from "node:path";
import type { Host } from "./host";

export interface Browser {
  key: string;
  name: string;
  engine: "chromium" | "firefox";
  /** Linux folders: the first is under the config folder or home, the rest are Flatpak and Snap. */
  linux?: string[];
  /** Under `Library/Application Support`. */
  mac?: string;
  /** Under the local or roaming application data folder of Windows. */
  windows?: ["local" | "roaming", string];
  /** Chromium: `application` of the Linux keyring entry and the name of its "Safe Storage". */
  secret?: { application: string; name: string };
}

const BROWSERS: Browser[] = [
  {
    key: "chrome",
    name: "Google Chrome",
    engine: "chromium",
    linux: ["@google-chrome", ".var/app/com.google.Chrome/config/google-chrome"],
    mac: "Google/Chrome",
    windows: ["local", "Google/Chrome/User Data"],
    secret: { application: "chrome", name: "Chrome" },
  },
  {
    key: "chromium",
    name: "Chromium",
    engine: "chromium",
    linux: [
      "@chromium",
      ".var/app/org.chromium.Chromium/config/chromium",
      "snap/chromium/common/chromium",
    ],
    mac: "Chromium",
    windows: ["local", "Chromium/User Data"],
    secret: { application: "chromium", name: "Chromium" },
  },
  {
    key: "edge",
    name: "Microsoft Edge",
    engine: "chromium",
    linux: ["@microsoft-edge", ".var/app/com.microsoft.Edge/config/microsoft-edge"],
    mac: "Microsoft Edge",
    windows: ["local", "Microsoft/Edge/User Data"],
    secret: { application: "chromium", name: "Microsoft Edge" },
  },
  {
    key: "brave",
    name: "Brave",
    engine: "chromium",
    linux: [
      "@BraveSoftware/Brave-Browser",
      ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
      "snap/brave/current/.config/BraveSoftware/Brave-Browser",
    ],
    mac: "BraveSoftware/Brave-Browser",
    windows: ["local", "BraveSoftware/Brave-Browser/User Data"],
    secret: { application: "brave", name: "Brave" },
  },
  {
    key: "vivaldi",
    name: "Vivaldi",
    engine: "chromium",
    linux: ["@vivaldi", ".var/app/com.vivaldi.Vivaldi/config/vivaldi"],
    mac: "Vivaldi",
    windows: ["local", "Vivaldi/User Data"],
    secret: { application: "chrome", name: "Vivaldi" },
  },
  {
    key: "opera",
    name: "Opera",
    engine: "chromium",
    linux: ["@opera", ".var/app/com.opera.Opera/config/opera", "snap/opera/current/.config/opera"],
    mac: "com.operasoftware.Opera",
    windows: ["roaming", "Opera Software/Opera Stable"],
    secret: { application: "chromium", name: "Opera" },
  },
  {
    key: "arc",
    name: "Arc",
    engine: "chromium",
    mac: "Arc/User Data",
    windows: [
      "local",
      "Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4/LocalCache/Local/Arc/User Data",
    ],
    secret: { application: "chromium", name: "Arc" },
  },
  {
    key: "firefox",
    name: "Firefox",
    engine: "firefox",
    linux: [
      ".mozilla/firefox",
      "@mozilla/firefox",
      ".var/app/org.mozilla.firefox/.mozilla/firefox",
      ".var/app/org.mozilla.firefox/config/mozilla/firefox",
      "snap/firefox/common/.mozilla/firefox",
    ],
    mac: "Firefox",
    windows: ["roaming", "Mozilla/Firefox"],
  },
  {
    key: "zen",
    name: "Zen",
    engine: "firefox",
    linux: [".zen", "@zen", ".var/app/app.zen_browser.zen/.zen"],
    mac: "zen",
    windows: ["roaming", "zen"],
  },
  {
    key: "librewolf",
    name: "LibreWolf",
    engine: "firefox",
    linux: [".librewolf", ".var/app/io.gitlab.librewolf-community/.librewolf"],
    mac: "librewolf",
    windows: ["roaming", "librewolf"],
  },
  {
    key: "waterfox",
    name: "Waterfox",
    engine: "firefox",
    linux: [".waterfox", ".var/app/net.waterfox.waterfox/.waterfox"],
    mac: "Waterfox",
    windows: ["roaming", "Waterfox"],
  },
];

export interface Root {
  browser: Browser;
  /** Stable part of a source id. */
  id: string;
  name: string;
  dir: string;
}

/** Every folder where one of these browsers keeps its profiles on this system. */
export function browserRoots({ platform, home, env }: Host): Root[] {
  return BROWSERS.flatMap((browser) => {
    const found = (dir: string, index = 0, suffix = ""): Root => ({
      browser,
      id: `${browser.key}:${index}`,
      name: `${browser.name}${suffix}`,
      dir,
    });
    if (platform === "darwin")
      return browser.mac ? [found(join(home, "Library/Application Support", browser.mac))] : [];
    if (platform === "win32") {
      if (!browser.windows) return [];
      const [kind, path] = browser.windows;
      const base =
        kind === "local"
          ? (env.LOCALAPPDATA ?? join(home, "AppData/Local"))
          : (env.APPDATA ?? join(home, "AppData/Roaming"));
      return [found(join(base, path))];
    }
    const config = env.XDG_CONFIG_HOME || join(home, ".config");
    return (browser.linux ?? []).map((path, index) => {
      const dir = path.startsWith("@") ? join(config, path.slice(1)) : join(home, path);
      const suffix = path.startsWith(".var/")
        ? " (Flatpak)"
        : path.startsWith("snap/")
          ? " (Snap)"
          : "";
      return found(dir, index, suffix);
    });
  });
}
