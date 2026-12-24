import { readFile } from "node:fs/promises";
import { extname, join } from "node:path";
import { z } from "zod";
import type { BrowserMode } from "../../../shared/browser";
import { entryPath } from "../zip";
import { permissionsOf } from "./permissions";

const Text = z.string().max(2_000);
const Action = z.object({
  default_popup: Text.optional(),
  default_icon: z.union([Text, z.record(z.string(), Text)]).optional(),
});
const Gecko = z.object({ gecko: z.object({ id: Text.optional() }).optional() });

export const ManifestSchema = z.looseObject({
  manifest_version: z.union([z.literal(2), z.literal(3)]),
  name: Text,
  version: Text,
  description: Text.optional(),
  default_locale: Text.optional(),
  permissions: z.array(z.unknown()).optional(),
  host_permissions: z.array(z.string()).optional(),
  content_scripts: z.array(z.looseObject({ matches: z.array(z.string()).optional() })).optional(),
  action: Action.optional(),
  browser_action: Action.optional(),
  page_action: Action.optional(),
  options_page: Text.optional(),
  options_ui: z.looseObject({ page: Text.optional() }).optional(),
  icons: z.record(z.string(), Text).optional(),
  background: z
    .looseObject({ service_worker: Text.optional(), scripts: z.array(z.string()).optional() })
    .optional(),
  browser_specific_settings: Gecko.optional(),
  applications: Gecko.optional(),
});
export type Manifest = z.infer<typeof ManifestSchema>;

/** Chrome allows comments and a byte order mark in its JSON files. */
export function parseLooseJson(text: string): unknown {
  let out = "";
  let inString = false;
  for (let at = text.charCodeAt(0) === 0xfeff ? 1 : 0; at < text.length; at += 1) {
    const character = text[at];
    if (inString) {
      out += character;
      if (character === "\\") out += text[++at] ?? "";
      else if (character === '"') inString = false;
    } else if (character === "/" && text[at + 1] === "/") {
      const line = text.indexOf("\n", at);
      at = line < 0 ? text.length : line - 1;
    } else if (character === "/" && text[at + 1] === "*") {
      const close = text.indexOf("*/", at + 2);
      at = close < 0 ? text.length : close + 1;
    } else {
      out += character;
      inString = character === '"';
    }
  }
  return JSON.parse(out);
}

export async function readManifest(folder: string): Promise<Manifest> {
  const text = await readFile(join(folder, "manifest.json"), "utf8").catch(() => {
    throw new Error("There is no manifest.json, so this is not an extension.");
  });
  const parsed = ManifestSchema.safeParse(parseLooseJson(text));
  if (!parsed.success)
    throw new Error(
      `manifest.json is not usable: ${parsed.error.issues[0]?.path.join(".")} ${parsed.error.issues[0]?.message}`,
    );
  return parsed.data;
}

const Messages = z.record(z.string(), z.looseObject({ message: z.string() }));

/** `__MSG_key__` texts come from the default locale's message file. */
async function localized(folder: string, manifest: Manifest) {
  let messages: Map<string, string> | undefined;
  if (manifest.default_locale) {
    try {
      const path = entryPath(folder, `_locales/${manifest.default_locale}/messages.json`);
      const all = Messages.parse(parseLooseJson(await readFile(path, "utf8")));
      messages = new Map(
        Object.entries(all).map(([key, value]) => [key.toLowerCase(), value.message]),
      );
    } catch {
      // A missing message file leaves the key names, which still identify the extension.
    }
  }
  return (text: string) => {
    if (!text.startsWith("__MSG_") || !text.endsWith("__")) return text;
    const key = text.slice(6, -2);
    return messages?.get(key.toLowerCase()) ?? key;
  };
}

const ICONS: Record<string, string> = { ".png": "image/png", ".svg": "image/svg+xml" };
const ICON_CHARS = 200_000;

async function icon(folder: string, manifest: Manifest): Promise<string | undefined> {
  const action = manifest.action ?? manifest.browser_action ?? manifest.page_action;
  const set =
    manifest.icons ?? (typeof action?.default_icon === "object" ? action.default_icon : undefined);
  // The largest one up to 128px, which is sharp in a list and small enough to send.
  const sized = Object.entries(set ?? {}).sort((a, b) => Number(a[0]) - Number(b[0]));
  const path =
    sized.findLast(([size]) => Number(size) <= 128)?.[1] ??
    sized[0]?.[1] ??
    (typeof action?.default_icon === "string" ? action.default_icon : undefined);
  const mime = path ? ICONS[extname(path).toLowerCase()] : undefined;
  if (!path || !mime) return undefined;
  try {
    const bytes = await readFile(entryPath(folder, path.startsWith("/") ? path.slice(1) : path));
    const data = `data:${mime};base64,${bytes.toString("base64")}`;
    return data.length <= ICON_CHARS ? data : undefined;
  } catch {
    return undefined;
  }
}

export const geckoId = (manifest: Manifest) =>
  manifest.browser_specific_settings?.gecko?.id ?? manifest.applications?.gecko?.id;

/** For a folder: add-ons only Firefox can run go to `browse`, everything else to `devtools`. */
export function folderMode(manifest: Manifest): BrowserMode {
  if (manifest.manifest_version === 2) return "browse";
  const background = manifest.background;
  return geckoId(manifest) && background?.scripts && !background.service_worker
    ? "browse"
    : "devtools";
}

const page = (path: string | undefined) => (path?.startsWith("/") ? path.slice(1) : path);

/** What lists and the approval question show, plus the pages that can be opened. */
export async function describeExtension(folder: string, manifest: Manifest) {
  const text = await localized(folder, manifest);
  const action = manifest.action ?? manifest.browser_action ?? manifest.page_action;
  const popup = page(action?.default_popup);
  const options = page(manifest.options_ui?.page ?? manifest.options_page);
  const picture = await icon(folder, manifest);
  return {
    name: text(manifest.name).slice(0, 200),
    version: manifest.version.slice(0, 60),
    description: text(manifest.description ?? "").slice(0, 1_000),
    permissions: permissionsOf(manifest),
    hasPopup: Boolean(popup),
    hasOptions: Boolean(options),
    ...(popup ? { popup } : {}),
    ...(options ? { options } : {}),
    ...(picture ? { icon: picture } : {}),
  };
}
