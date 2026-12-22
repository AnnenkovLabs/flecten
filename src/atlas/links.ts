import { posix } from "node:path";
import { fromMarkdown } from "mdast-util-from-markdown";
import type { AtlasEntry } from "../../shared/atlas";

export function wikiLinks(text: string) {
  const links: string[] = [];
  let cursor = 0;
  for (;;) {
    const start = text.indexOf("[[", cursor);
    if (start === -1) break;
    const end = text.indexOf("]]", start + 2);
    if (end === -1) break;
    links.push(text.slice(start + 2, end));
    cursor = end + 2;
  }
  return links;
}

export function pageNames(entry: AtlasEntry) {
  return [entry.path.slice(0, -3), entry.title, entry.path];
}

export function pageLinks(path: string, body: string) {
  const paths = new Set<string>();
  const nodes = [...fromMarkdown(body).children];
  while (nodes.length) {
    const node = nodes.pop();
    if (!node) continue;
    if ("children" in node) nodes.push(...node.children);
    if (node.type !== "link" && node.type !== "definition") continue;
    const target = node.url.split("#")[0];
    if (!target) continue;
    let decoded = target;
    try {
      decoded = decodeURIComponent(target);
    } catch {
      // A literal percent sign can be part of a filename.
    }
    paths.add(posix.normalize(decoded));
    paths.add(posix.join(posix.dirname(path), decoded));
  }
  return { paths, wiki: new Set(wikiLinks(body)) };
}
