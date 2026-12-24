import { createHash } from "node:crypto";
import { cp, readFile, stat, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import type { ExtensionBuild } from "../../../shared/browser-library";
import { unpackArchive } from "./archive";
import { readCrx } from "./crx";
import { folderMode, geckoId, parseLooseJson, readManifest } from "./manifest";
import { chromeCrx, type Fetch, firefoxXpi, type Source } from "./sources";

/** Puts a source's files into an empty folder, ready to be loaded, and says what they are. */

export interface Unpacked {
  id: string;
  mode: ExtensionBuild["mode"];
  source: ExtensionBuild["source"];
  from: string;
}

/**
 * Changes only Chrome needs: the developer's key keeps the store's id, and `split` lets the
 * extension's pages open in the chat's separate (incognito-like) browser context.
 */
async function adaptForChrome(folder: string, publicKey?: Buffer): Promise<void> {
  const path = join(folder, "manifest.json");
  const manifest = parseLooseJson(await readFile(path, "utf8")) as Record<string, unknown>;
  if (publicKey) manifest.key = publicKey.toString("base64");
  manifest.incognito = "split";
  await writeFile(path, JSON.stringify(manifest, null, 2));
}

export async function unpack(
  source: Source,
  folder: string,
  signal: AbortSignal,
  get: Fetch,
): Promise<Unpacked> {
  if (source.kind === "chrome-web-store") {
    const crx = readCrx(await chromeCrx(source.id, signal, get));
    if (crx.id !== source.id)
      throw new Error(`The store sent another extension (${crx.id}) than the one asked for.`);
    // Chrome refuses to load an unpacked folder that holds the store's own `_metadata`.
    await unpackArchive(crx.zip, folder, (name) => name.startsWith("_metadata/"));
    await readManifest(folder);
    await adaptForChrome(folder, crx.publicKey);
    return {
      id: crx.id,
      mode: "devtools",
      source: source.kind,
      from: `https://chromewebstore.google.com/detail/${crx.id}`,
    };
  }
  if (source.kind === "firefox-add-ons") {
    const { id, bytes } = await firefoxXpi(source.slug, signal, get);
    await unpackArchive(bytes, folder);
    await readManifest(folder);
    return {
      id,
      mode: "browse",
      source: source.kind,
      from: `https://addons.mozilla.org/firefox/addon/${source.slug}/`,
    };
  }
  if (!(await stat(source.path).catch(() => undefined))?.isDirectory())
    throw new Error(`${source.path} is not a folder.`);
  const manifest = await readManifest(source.path);
  const mode = folderMode(manifest);
  await cp(source.path, folder, {
    recursive: true,
    dereference: true,
    filter: (path) => basename(path) !== ".git",
  });
  if (mode === "devtools") await adaptForChrome(folder);
  const hash = createHash("sha256").update(source.path).digest("hex").slice(0, 16);
  return {
    id: (mode === "browse" ? geckoId(manifest) : undefined) ?? `folder-${hash}`,
    mode,
    source: "folder",
    from: source.path,
  };
}
