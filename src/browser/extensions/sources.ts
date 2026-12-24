import { createHash } from "node:crypto";
import { homedir } from "node:os";
import { resolve } from "node:path";
import { z } from "zod";

/** Where an extension comes from, and its bytes for the two stores. */

export type Source =
  | { kind: "chrome-web-store"; id: string }
  | { kind: "firefox-add-ons"; slug: string }
  | { kind: "folder"; path: string };

const MAX_BYTES = 100 * 1024 * 1024;
const TIMEOUT_MS = 120_000;

/** Chrome ids are 32 letters from `a` to `p`. */
const isChromeId = (text: string) =>
  text.length === 32 && [...text].every((letter) => letter >= "a" && letter <= "p");

export function parseSource(from: string): Source {
  const text = from.trim();
  if (isChromeId(text)) return { kind: "chrome-web-store", id: text };
  if (text.startsWith("https://") || text.startsWith("http://")) {
    const url = new URL(text);
    const parts = url.pathname.split("/").filter(Boolean);
    if (url.hostname === "chromewebstore.google.com" || url.hostname === "chrome.google.com") {
      const id = parts.find(isChromeId);
      if (id) return { kind: "chrome-web-store", id };
    }
    if (url.hostname === "addons.mozilla.org") {
      const slug = parts[parts.indexOf("addon") + 1];
      // An add-on id in braces arrives percent encoded.
      if (parts.includes("addon") && slug)
        return { kind: "firefox-add-ons", slug: decodeURIComponent(slug) };
    }
    throw new Error(
      "Give a Chrome Web Store or addons.mozilla.org address of one extension, or a folder.",
    );
  }
  const path = text.startsWith("~/") ? `${homedir()}${text.slice(1)}` : text;
  return { kind: "folder", path: resolve(path) };
}

export type Fetch = (url: string, init: { signal: AbortSignal }) => Promise<Response>;

export async function download(url: string, signal: AbortSignal, get: Fetch): Promise<Buffer> {
  const limit = AbortSignal.any([signal, AbortSignal.timeout(TIMEOUT_MS)]);
  const response = await get(url, { signal: limit });
  if (!response.ok || !response.body)
    throw new Error(`The store answered HTTP ${response.status}.`);
  const chunks: Uint8Array[] = [];
  let length = 0;
  for await (const chunk of response.body) {
    length += chunk.byteLength;
    if (length > MAX_BYTES) throw new Error("The extension is larger than 100 MB.");
    chunks.push(chunk);
  }
  return Buffer.concat(chunks, length);
}

/** The newest CRX of an extension, from the address Chrome itself updates from. */
export async function chromeCrx(id: string, signal: AbortSignal, get: Fetch): Promise<Buffer> {
  const query = new URLSearchParams({
    response: "redirect",
    // Newer than any release, so that no version is withheld for being too new.
    prodversion: "999.0.0.0",
    acceptformat: "crx3",
    x: `id=${id}&uc`,
  });
  const bytes = await download(
    `https://clients2.google.com/service/update2/crx?${query}`,
    signal,
    get,
  );
  if (!bytes.length) throw new Error("The Chrome Web Store has no extension with this id.");
  return bytes;
}

const AddonSchema = z.object({
  guid: z.string().min(1).max(200),
  current_version: z.object({
    file: z.object({ url: z.url(), hash: z.string().startsWith("sha256:") }),
  }),
});

/** The newest XPI of an add-on, checked against the SHA-256 the store's API names. */
export async function firefoxXpi(
  slug: string,
  signal: AbortSignal,
  get: Fetch,
): Promise<{ id: string; bytes: Buffer }> {
  const api = `https://addons.mozilla.org/api/v5/addons/addon/${encodeURIComponent(slug)}/`;
  const addon = AddonSchema.parse(JSON.parse((await download(api, signal, get)).toString("utf8")));
  const { url, hash } = addon.current_version.file;
  if (new URL(url).protocol !== "https:") throw new Error("The store gave an unsafe address.");
  const bytes = await download(url, signal, get);
  if (`sha256:${createHash("sha256").update(bytes).digest("hex")}` !== hash)
    throw new Error("The downloaded add-on does not match the store's checksum.");
  return { id: addon.guid, bytes };
}
