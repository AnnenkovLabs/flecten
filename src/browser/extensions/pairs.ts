import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import type { ExtensionOffer } from "../../../shared/browser-library";
import { atomicWrite } from "../../util/atomic";
import { download, type Fetch } from "./sources";

/** Which add-on in one store is which extension in the other. */

const MAPPINGS =
  "https://services.addons.mozilla.org/api/v5/addons/browser-mappings/?browser=chrome&page_size=100";
const SEARCH = "https://addons.mozilla.org/api/v5/addons/search/";
const DAY_MS = 86_400_000;
const MAX_PAGES = 20;

const PageSchema = z.object({
  next: z
    .url()
    .refine((url) => url.startsWith("https://services.addons.mozilla.org/"))
    .nullable(),
  results: z.array(z.object({ extension_id: z.string(), addon_guid: z.string() })),
});
const CacheSchema = z.object({ at: z.number(), pairs: z.array(z.tuple([z.string(), z.string()])) });

const SearchSchema = z.object({
  results: z.array(
    z.object({
      slug: z.string().min(1),
      name: z.record(z.string(), z.string().nullable()),
      default_locale: z.string(),
      authors: z.array(z.object({ name: z.string() })),
      average_daily_users: z.number().int().nonnegative(),
    }),
  ),
});

export const addonPage = (slug: string) =>
  `https://addons.mozilla.org/firefox/addon/${encodeURIComponent(slug)}/`;

async function json(url: string, signal: AbortSignal, get: Fetch): Promise<unknown> {
  return JSON.parse((await download(url, signal, get)).toString("utf8"));
}

/** Mozilla's own list of pairs, kept for a day; a stale copy beats none. */
export function openPairs(root: string, get: Fetch) {
  const file = join(root, "pairs.json");

  async function read(signal: AbortSignal): Promise<[string, string][]> {
    const cached = await readFile(file, "utf8")
      .then((text) => CacheSchema.parse(JSON.parse(text)))
      .catch(() => undefined);
    if (cached && Date.now() - cached.at < DAY_MS) return cached.pairs;
    try {
      const pairs: [string, string][] = [];
      let url: string | null = MAPPINGS;
      for (let page = 0; url && page < MAX_PAGES; page += 1) {
        const answer: z.infer<typeof PageSchema> = PageSchema.parse(await json(url, signal, get));
        for (const pair of answer.results) pairs.push([pair.extension_id, pair.addon_guid]);
        url = answer.next;
      }
      await mkdir(root, { recursive: true });
      await atomicWrite(file, JSON.stringify({ at: Date.now(), pairs }), 0o600);
      return pairs;
    } catch {
      signal.throwIfAborted();
      return cached?.pairs ?? [];
    }
  }

  return {
    /** The other store's address for a store build, when Mozilla names one. */
    async address(
      build: { source: string; key: string },
      signal: AbortSignal,
    ): Promise<string | undefined> {
      if (build.source === "folder") return undefined;
      const pairs = await read(signal);
      if (build.source === "firefox-add-ons")
        return pairs.find(([, guid]) => guid === build.key)?.[0];
      const guid = pairs.find(([chrome]) => chrome === build.key)?.[1];
      return guid && addonPage(guid);
    },
  };
}

/** Add-ons with a similar name, for someone to choose from; never picked by the program. */
export async function searchAddons(
  name: string,
  signal: AbortSignal,
  get: Fetch,
): Promise<ExtensionOffer["candidates"]> {
  const query = new URLSearchParams({
    q: name.slice(0, 100),
    type: "extension",
    app: "firefox",
    page_size: "5",
  });
  const found = SearchSchema.parse(await json(`${SEARCH}?${query}`, signal, get));
  return found.results.slice(0, 5).map((addon) => ({
    from: addonPage(addon.slug),
    name: (addon.name["en-US"] ?? addon.name[addon.default_locale] ?? addon.slug).slice(0, 200),
    author: addon.authors
      .map((author) => author.name)
      .join(", ")
      .slice(0, 200),
    users: addon.average_daily_users,
  }));
}
