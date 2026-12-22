import type { JSONContent } from "@tiptap/core";
import { z } from "zod";

const KEY = "flecten.formatted-prompts.v1";
const MAX_ENTRIES = 200;
const MAX_CHARS = 1_500_000;
const storedSchema = z.array(z.tuple([z.string(), z.object({ type: z.string() }).loose()]));

// ponytail: kept per device, so a message sent from another device shows as plain Markdown;
// store the document with the message to lift this.
let cache: Map<string, JSONContent> | undefined;

/** Two independent 32-bit hashes and the length: enough to tell a few hundred prompts apart. */
function keyOf(text: string): string {
  let a = 0x811c9dc5;
  let b = 0x01000193;
  for (let index = 0; index < text.length; index += 1) {
    const code = text.charCodeAt(index);
    a = Math.imul(a ^ code, 0x01000193);
    b = Math.imul(b ^ code, 0x85ebca6b);
  }
  return `${text.length}:${(a >>> 0).toString(36)}:${(b >>> 0).toString(36)}`;
}

function entries(): Map<string, JSONContent> {
  if (cache) return cache;
  cache = new Map();
  try {
    const stored = storedSchema.safeParse(
      JSON.parse(globalThis.localStorage?.getItem(KEY) ?? "[]"),
    );
    if (stored.success) cache = new Map(stored.data as [string, JSONContent][]);
  } catch {
    // Unreadable storage only costs the formatting of older messages.
  }
  return cache;
}

/**
 * Remembers that this exact Markdown was composed with formatting. A message is shown formatted only
 * when the composer formatted it, so typed `*` and `#` never turn into styling by accident.
 */
export function rememberFormatted(text: string, doc: JSONContent | undefined): void {
  const map = entries();
  const key = keyOf(text);
  if (!doc) {
    if (!map.delete(key)) return;
  } else {
    map.delete(key);
    map.set(key, doc);
  }
  const list = [...map];
  let size = 0;
  let from = list.length;
  while (from > 0 && list.length - from < MAX_ENTRIES) {
    size += JSON.stringify(list[from - 1]).length;
    if (size > MAX_CHARS) break;
    from -= 1;
  }
  try {
    globalThis.localStorage?.setItem(KEY, JSON.stringify(list.slice(from)));
  } catch {
    // A full profile keeps the entry for this window only.
  }
}

export function recallFormatted(text: string): JSONContent | undefined {
  const map = entries();
  return map.size ? map.get(keyOf(text)) : undefined;
}

/** The same document after a chip is taken out of it, for a message sent without its address. */
export function withoutChip(node: JSONContent, path: string): JSONContent {
  if (!node.content) return node;
  return {
    ...node,
    content: node.content
      .filter((child) => child.type !== "mention" || child.attrs?.path !== path)
      .map((child) => withoutChip(child, path)),
  };
}
