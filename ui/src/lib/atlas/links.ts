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
/**
 * `Name#section|label`. A title may hold `|` or `#` itself, so the whole goes first, then without the
 * label, then without the section, as the core reads it.
 */
export function wikiParts(inside: string) {
  const bar = inside.indexOf("|");
  let named = bar < 0 ? inside : inside.slice(0, bar);
  // In a table the bar is written `\\|`.
  while (named.endsWith("\\")) named = named.slice(0, -1);
  const label = bar < 0 ? "" : inside.slice(bar + 1).trim();
  const hash = named.indexOf("#");
  return { names: [inside, named, hash < 0 ? named : named.slice(0, hash)], named, label };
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
  for (const name of wikiParts(target).names) {
    const page = index.get(name.toLowerCase());
    if (page) return page;
  }
}
/** What a `[[..]]` reads as: its label, else the page's title, else what it names. */
export function wikiLabel(inside: string, page: PageLink | undefined) {
  const { names, named, label } = wikiParts(inside);
  const whole =
    !!page && [page.title, page.path].some((n) => n.toLowerCase() === names[0]?.toLowerCase());
  return (!whole && label) || page?.title || named;
}
