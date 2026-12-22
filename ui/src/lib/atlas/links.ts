import type { AtlasEntry } from "../../../../shared/atlas";
import type { AtlasSpace } from "./api";
export type PageLink = AtlasEntry & { space: AtlasSpace };
export function wikiQuery(text: string, caret: number) {
  const start = text.lastIndexOf("[[", caret - 2);
  if (start < 0 || start + 2 > caret) return;
  const query = text.slice(start + 2, caret);
  if (!query.includes("]") && !query.includes("\n") && !query.includes("["))
    return { start, query };
}
export function matches(pages: PageLink[], query: string) {
  const key = query.toLowerCase();
  return pages.filter(
    (p) => p.title.toLowerCase().includes(key) || p.path.toLowerCase().includes(key),
  );
}
const indexes = new WeakMap<PageLink[], Map<string, PageLink>>();
/** The page list is replaced when it changes, never mutated, so its index lives as long as it does. */
export function resolvePage(pages: PageLink[], target: string) {
  let index = indexes.get(pages);
  if (!index) {
    index = new Map();
    for (const page of pages) {
      const path = page.path.toLowerCase();
      const keys = [path, page.title.toLowerCase()];
      if (path.endsWith(".md")) keys.push(path.slice(0, -3));
      for (const key of keys) if (!index.has(key)) index.set(key, page);
    }
    indexes.set(pages, index);
  }
  return index.get(target.toLowerCase());
}
