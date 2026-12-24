import { z } from "zod";
import type { McpDraft } from "../../../shared/mcp";
import { mcpSavedIcon } from "../icon";
import { draftId } from "./draft";
import { registryDrafts } from "./server-json";

export { registryDrafts };

const URL_BASE = "https://registry.modelcontextprotocol.io/v0.1/servers";
const TIMEOUT_MS = 8000;
const MAX_BYTES = 4 * 1024 * 1024;
const CACHE_SIZE = 100;
const CACHE_MS = 60 * 60 * 1000;
/** The results on the first screen get their pictures; a slow one is left out rather than waited for. */
const PICTURES = 20;
const PICTURES_MS = 1500;
const cache = new Map<string, { at: number; drafts: McpDraft[] }>();

const ResponseSchema = z.object({
  servers: z.array(
    z.object({
      server: z.unknown(),
      _meta: z
        .object({
          "io.modelcontextprotocol.registry/official": z.object({ status: z.string() }).optional(),
        })
        .optional(),
    }),
  ),
});

export interface SearchOptions {
  signal?: AbortSignal | undefined;
  fetch?: typeof fetch | undefined;
  now?: (() => number) | undefined;
}

async function boundedText(response: Response): Promise<string> {
  const chunks: Uint8Array[] = [];
  let size = 0;
  for await (const chunk of response.body ?? []) {
    size += chunk.byteLength;
    if (size > MAX_BYTES) throw new Error("The MCP registry answer is too large");
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString("utf8");
}

export async function searchRegistry(query: string, options: SearchOptions): Promise<McpDraft[]> {
  const search = query.trim();
  if (search.length < 3) return [];
  const now = (options.now ?? Date.now)();
  const kept = cache.get(search);
  if (kept && now - kept.at < CACHE_MS) return structuredClone(kept.drafts);
  const url = new URL(URL_BASE);
  url.search = new URLSearchParams({ search, version: "latest", limit: "50" }).toString();
  const timeout = AbortSignal.timeout(TIMEOUT_MS);
  const response = await (options.fetch ?? fetch)(url.toString(), {
    redirect: "error",
    signal: options.signal ? AbortSignal.any([options.signal, timeout]) : timeout,
  });
  if (!response.ok) throw new Error(`The MCP registry answered ${response.status}`);
  const { servers } = ResponseSchema.parse(JSON.parse(await boundedText(response)));
  const taken = new Set<string>();
  const drafts = servers
    .filter(
      (entry) => entry._meta?.["io.modelcontextprotocol.registry/official"]?.status === "active",
    )
    .flatMap((entry) => registryDrafts(entry.server))
    .map((draft) => {
      const id = draftId(draft.id, taken);
      taken.add(id);
      return { ...draft, id };
    });
  const late = new Promise<undefined>((resolve) => setTimeout(resolve, PICTURES_MS, undefined));
  const pictures = new Map<string, Promise<string | undefined>>();
  await Promise.all(
    drafts.slice(0, PICTURES).map(async (draft, index) => {
      const source = draft.iconSource;
      if (!source) return;
      const picture = pictures.get(source) ?? mcpSavedIcon(source);
      pictures.set(source, picture);
      const icon = await Promise.race([picture, late]);
      if (icon) drafts[index] = { ...draft, icon };
    }),
  );
  cache.delete(search);
  cache.set(search, { at: now, drafts });
  if (cache.size > CACHE_SIZE) cache.delete(cache.keys().next().value ?? "");
  return structuredClone(drafts);
}
