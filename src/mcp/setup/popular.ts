import { z } from "zod";
import { type McpCatalog, type McpDraft, McpDraftSchema } from "../../../shared/mcp";
import { draftId, finishDraft } from "./draft";
import data from "./popular.json";
import { type SearchOptions, searchRegistry } from "./registry";

const popular = z.array(McpDraftSchema).parse(data);

export function popularDrafts(): McpDraft[] {
  return structuredClone(popular).flatMap((draft) => finishDraft(draft, Bun.which) ?? []);
}

/** What makes two entries the same server: the address, or the program without package versions. */
function identity({ server }: McpDraft): string {
  if (server.kind === "remote")
    return server.url.endsWith("/") ? server.url.slice(0, -1) : server.url;
  const unversioned = server.args.map((arg) => {
    const at = arg.lastIndexOf("@");
    return at > 0 ? arg.slice(0, at) : arg;
  });
  return JSON.stringify([server.command, ...unversioned]);
}

/** A pasted server that is one of ours gets its proper name and description, unless the person named it. */
export function introduced(draft: McpDraft): McpDraft {
  const ours = popular.find((entry) => identity(entry) === identity(draft));
  if (!ours || draft.name.toLowerCase() !== ours.id) return draft;
  return { ...draft, name: ours.name, description: draft.description ?? ours.description };
}

export async function mcpCatalog(query: string, options: SearchOptions): Promise<McpCatalog> {
  const needle = query.trim().toLowerCase();
  const all = popularDrafts();
  const entries = all.filter((draft) =>
    [draft.name, draft.id, draft.description].some((text) => text?.toLowerCase().includes(needle)),
  );
  if (!needle) return { entries, registry: true };
  let found: McpDraft[];
  try {
    found = await searchRegistry(query, options);
  } catch (error) {
    if (options.signal?.aborted) throw error;
    return { entries, registry: false };
  }
  const known = new Set(all.map(identity));
  const taken = new Set(all.map((draft) => draft.id));
  for (const draft of found) {
    if (known.has(identity(draft))) continue;
    const id = draftId(draft.id, taken);
    taken.add(id);
    entries.push({ ...draft, id });
  }
  return { entries, registry: true };
}
