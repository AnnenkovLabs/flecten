import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { BrowserMode } from "../../../shared/browser";
import { geckoId, type Manifest, parseLooseJson, readManifest } from "./manifest";

/** Makes one browser's package loadable in the other by changing its manifest. */

/** Permissions that only one of the two has; a package that requires one cannot move over. */
const ONLY_CHROME = new Set([
  "debugger",
  "declarativeContent",
  "desktopCapture",
  "documentScan",
  "fileBrowserHandler",
  "fileSystemProvider",
  "gcm",
  "loginState",
  "offscreen",
  "pageCapture",
  "platformKeys",
  "printerProvider",
  "printing",
  "processes",
  "readingList",
  "sidePanel",
  "tabCapture",
  "tts",
  "ttsEngine",
  "vpnProvider",
  "wallpaper",
  "webAuthenticationProxy",
]);
const ONLY_FIREFOX = new Set([
  "browserSettings",
  "captivePortal",
  "contextualIdentities",
  "dns",
  "find",
  "menus",
  "pkcs11",
  "theme",
  "webRequestBlocking",
  "webRequestFilterResponse",
]);
/** Top-level manifest keys Firefox reads; the rest is dropped. */
const FIREFOX_KEYS = new Set([
  "action",
  "applications",
  "author",
  "background",
  "browser_action",
  "browser_specific_settings",
  "chrome_settings_overrides",
  "chrome_url_overrides",
  "commands",
  "content_scripts",
  "content_security_policy",
  "declarative_net_request",
  "default_locale",
  "description",
  "devtools_page",
  "homepage_url",
  "host_permissions",
  "icons",
  "incognito",
  "manifest_version",
  "name",
  "omnibox",
  "optional_host_permissions",
  "optional_permissions",
  "options_page",
  "options_ui",
  "page_action",
  "permissions",
  "short_name",
  "version",
  "web_accessible_resources",
]);

export function adaptable(manifest: Manifest, to: BrowserMode): boolean {
  // Chrome no longer runs Manifest V2.
  if (to === "devtools" && manifest.manifest_version !== 3) return false;
  return !(manifest.permissions ?? []).some((permission) => {
    if (typeof permission !== "string") return false;
    if (to === "devtools") return ONLY_FIREFOX.has(permission);
    return (
      ONLY_CHROME.has(permission) ||
      permission.startsWith("enterprise.") ||
      permission.startsWith("system.")
    );
  });
}

type Json = Record<string, unknown>;

function forFirefox(manifest: Manifest, raw: Json, key: string): Json {
  const out = Object.fromEntries(Object.entries(raw).filter(([name]) => FIREFOX_KEYS.has(name)));
  const settings = (raw.browser_specific_settings ?? {}) as { gecko?: Json };
  const id = geckoId(manifest) ?? `${key}@adapted.flecten`;
  out.browser_specific_settings = { ...settings, gecko: { ...settings.gecko, id } };
  const { service_worker, ...background } = manifest.background ?? {};
  if (service_worker) out.background = { ...background, scripts: [service_worker] };
  // Firefox refuses an extension that asks for `split`.
  if (out.incognito === "split") delete out.incognito;
  if (manifest.options_page && !out.options_ui)
    out.options_ui = { page: manifest.options_page, open_in_tab: true };
  delete out.options_page;
  return out;
}

/** Chrome runs one worker file, so several background scripts are pulled in by a new one. */
async function worker(folder: string, manifest: Manifest): Promise<Json | undefined> {
  const { scripts, service_worker, ...background } = manifest.background ?? {};
  if (service_worker || !scripts?.length) return undefined;
  if (scripts.length === 1) return { ...background, service_worker: scripts[0] };
  const paths = scripts.map((script) =>
    JSON.stringify(script.startsWith("/") ? script : `/${script}`),
  );
  const body =
    background.type === "module"
      ? paths.map((path) => `import ${path};`).join("\n")
      : `importScripts(${paths.join(", ")});`;
  await writeFile(join(folder, "flecten-worker.js"), `${body}\n`);
  return { ...background, service_worker: "flecten-worker.js" };
}

async function forChrome(folder: string, manifest: Manifest, raw: Json): Promise<Json> {
  const { browser_specific_settings: _b, applications: _a, ...out } = raw;
  const background = await worker(folder, manifest);
  if (background) out.background = background;
  // Lets its pages open in the chat's separate (incognito-like) browser context.
  out.incognito = "split";
  return out;
}

/** Rewrites the manifest of a copy; `key` names the extension when it has no Firefox id. */
export async function adapt(folder: string, to: BrowserMode, key: string): Promise<void> {
  const manifest = await readManifest(folder);
  const path = join(folder, "manifest.json");
  const raw = parseLooseJson(await readFile(path, "utf8")) as Json;
  const out =
    to === "browse" ? forFirefox(manifest, raw, key) : await forChrome(folder, manifest, raw);
  await writeFile(path, JSON.stringify(out, null, 2));
}
