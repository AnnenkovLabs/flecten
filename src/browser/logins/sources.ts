import { readFile, realpath, stat } from "node:fs/promises";
import { basename, isAbsolute, join } from "node:path";
import { z } from "zod";
import type { LoginSource } from "../../../shared/browser";
import type { Host } from "./host";
import { type Browser, browserRoots, type Root } from "./locations";

export interface Profile {
  source: LoginSource;
  browser: Browser;
  root: string;
  dir: string;
  /** When its logins were last written. */
  used: number;
}

const LocalStateSchema = z.object({
  profile: z
    .object({ info_cache: z.record(z.string(), z.object({ name: z.string().optional() })) })
    .optional(),
  os_crypt: z
    .object({
      encrypted_key: z.string().optional(),
      app_bound_encrypted_key: z.string().optional(),
    })
    .optional(),
});

export async function readLocalState(root: string): Promise<z.infer<typeof LocalStateSchema>> {
  try {
    const text = await readFile(join(root, "Local State"), "utf8");
    return LocalStateSchema.parse(JSON.parse(text));
  } catch {
    return {};
  }
}

/** Where a Chromium profile keeps cookies: newer versions moved them under `Network`. */
export const chromiumCookieFiles = (dir: string) => [
  join(dir, "Network", "Cookies"),
  join(dir, "Cookies"),
];

export const CHROMIUM_LOGIN_FILES = ["Login Data", "Login Data For Account"];

async function lastWritten(paths: string[]): Promise<number | undefined> {
  const times = await Promise.all(
    paths.map((path) =>
      stat(path).then(
        (info) => info.mtimeMs,
        () => undefined,
      ),
    ),
  );
  const found = times.filter((time) => time !== undefined);
  return found.length > 0 ? Math.max(...found) : undefined;
}

async function profile(
  root: Root,
  key: string,
  dir: string,
  name: string,
  files: string[],
  blocked: boolean,
): Promise<Profile | undefined> {
  const used = await lastWritten(files);
  if (used === undefined) return undefined;
  const access = blocked ? "blocked" : "ready";
  return {
    source: {
      id: `${root.id}:${key}`,
      browser: root.name,
      profile: name,
      usedAt: Math.round(used),
      cookies: access,
      passwords: access,
    },
    browser: root.browser,
    root: root.dir,
    // Firefox can reach one profile through its old and its new folder.
    dir: await realpath(dir),
    used,
  };
}

async function chromiumProfiles(root: Root, host: Host) {
  const state = await readLocalState(root.dir);
  // Windows Chrome locks newer entries to itself; the export file is the way in.
  const blocked = host.platform === "win32" && Boolean(state.os_crypt?.app_bound_encrypted_key);
  const names = new Map(
    Object.entries(state.profile?.info_cache ?? {}).map(([key, info]) => [key, info.name]),
  );
  if (names.size === 0) names.set("Default", undefined);
  // Opera keeps its one profile in the root itself.
  names.set(".", names.get("."));
  return Promise.all(
    [...names]
      .filter(([key]) => key === "." || (basename(key) === key && key !== ".."))
      .map(([key, name]) => {
        const dir = join(root.dir, key);
        const files = [
          ...chromiumCookieFiles(dir),
          ...CHROMIUM_LOGIN_FILES.map((file) => join(dir, file)),
        ];
        const shown = name ?? (key === "." ? "Default" : key);
        return profile(root, key, dir, shown, files, blocked);
      }),
  );
}

function iniSections(text: string): Map<string, string>[] {
  const sections: { title: string; values: Map<string, string> }[] = [];
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (line.startsWith("[") && line.endsWith("]"))
      sections.push({ title: line.slice(1, -1), values: new Map() });
    const at = line.indexOf("=");
    if (at > 0) sections.at(-1)?.values.set(line.slice(0, at), line.slice(at + 1));
  }
  return sections.filter(({ title }) => title.startsWith("Profile")).map(({ values }) => values);
}

async function firefoxProfiles(root: Root) {
  const text = await readFile(join(root.dir, "profiles.ini"), "utf8").catch(() => "");
  return Promise.all(
    iniSections(text).map((section) => {
      const path = section.get("Path");
      if (!path) return undefined;
      const dir =
        section.get("IsRelative") === "0" || isAbsolute(path) ? path : join(root.dir, path);
      const files = [join(dir, "cookies.sqlite"), join(dir, "logins.json")];
      return profile(root, path, dir, section.get("Name") ?? basename(dir), files, false);
    }),
  );
}

/** Installed profiles, most recently used first. Reads names and file times only. */
export async function profiles(host: Host): Promise<Profile[]> {
  const found = await Promise.all(
    browserRoots(host).map((root) =>
      root.browser.engine === "chromium" ? chromiumProfiles(root, host) : firefoxProfiles(root),
    ),
  );
  const byFolder = new Map<string, Profile>();
  for (const entry of found.flat())
    if (entry && !byFolder.has(entry.dir)) byFolder.set(entry.dir, entry);
  return [...byFolder.values()].sort((a, b) => b.used - a.used);
}

export async function safariSource(host: Host): Promise<LoginSource | undefined> {
  if (host.platform !== "darwin") return undefined;
  if ((await lastWritten([join(host.home, "Library/Safari")])) === undefined) return undefined;
  return {
    id: "safari",
    browser: "Safari",
    profile: "Default",
    cookies: "blocked",
    passwords: "blocked",
  };
}
