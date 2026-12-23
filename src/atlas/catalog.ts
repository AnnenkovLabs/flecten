import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile, stat } from "node:fs/promises";
import { basename } from "node:path";
import { promisify } from "node:util";
import {
  AtlasCanvasSchema,
  type AtlasEntry,
  AtlasEntrySchema,
  type AtlasFrontmatter,
  type AtlasSearchHit,
  type AtlasTree,
  type LocalAtlasSpace,
} from "../../shared/atlas";
import { LINES_ATLAS_FOLDER } from "../../shared/lines";
import { boardMeta } from "./boards";
import { checkedPath, children } from "./files";
import { filePage } from "./frontmatter";
import { pageExcerpt, pageLinks, pageNames } from "./links";

/** Personal folders the products keep, by the name a person knows. */
const PRODUCTS = new Map([
  ["flamewake", "Flamewake"],
  [LINES_ATLAS_FOLDER, "Lines"],
]);

export function canvas(text: string) {
  return AtlasCanvasSchema.parse(JSON.parse(text));
}

export async function outdated(cwd: string | null, meta: AtlasFrontmatter, signal: AbortSignal) {
  if (!cwd) return [];
  const sources = meta.sources ?? [];
  const dates = await Promise.all(
    sources.map(async (source) => {
      const result = await promisify(execFile)("git", ["log", "-1", "--format=%cI", "--", source], {
        cwd,
        signal,
        timeout: 5000,
        encoding: "utf8",
      }).catch(() => undefined);
      signal.throwIfAborted();
      return result && Date.parse(result.stdout.trim()) > Date.parse(meta.updated);
    }),
  );
  return sources.filter((_, index) => dates[index]);
}

export class Catalog {
  readonly entries: AtlasEntry[];
  readonly pages = new Map<string, ReturnType<typeof pageLinks>>();
  readonly names = new Map<string, string>();
  readonly documents = new Map<string, string>();

  constructor(readonly tree: AtlasTree) {
    this.entries = tree.entries;
  }

  backlinks(path: string, title: string) {
    const names = [title, path.slice(0, -3), path];
    return this.entries.flatMap((entry) => {
      const links = this.pages.get(entry.path);
      if (!links || entry.path === path) return [];
      if (!links.paths.has(path) && !names.some((name) => links.wiki.has(name))) return [];
      return [{ path: entry.path, title: entry.title }];
    });
  }

  search(query: string, titles: boolean, limit: number) {
    const hits: AtlasSearchHit[] = [];
    const needle = query.toLowerCase();
    for (const { path, title, kind } of this.entries) {
      if (hits.length >= limit) break;
      if (kind === "folder") continue;
      const hit = { space: this.tree.space, path, title };
      if (titles) {
        if (title.toLowerCase().includes(needle)) hits.push({ ...hit, line: 0, excerpt: title });
        continue;
      }
      const text = this.documents.get(path);
      if (!text) continue;
      for (const [i, line] of text.split("\n").entries()) {
        if (line.toLowerCase().includes(needle)) hits.push({ ...hit, line: i + 1, excerpt: line });
        if (hits.length >= limit) break;
      }
    }
    return hits;
  }
}

interface Parsed {
  stamp: string;
  entry: AtlasEntry;
  /** Searchable text: the page body, or what the canvas shows, a line per card. */
  text: string;
  links?: ReturnType<typeof pageLinks>;
}

/** Parsed files of one space by path, so a rescan reads only what changed. */
export type ParsedFiles = Map<string, Parsed>;

function canvasText(text: string) {
  try {
    const { nodes, edges } = canvas(text);
    const shown = nodes.map((node) =>
      node.type === "text"
        ? node.text
        : node.type === "file"
          ? node.file
          : node.type === "link"
            ? node.url
            : node.label,
    );
    return [...shown, ...edges.map((edge) => edge.label)].filter(Boolean).join("\n");
  } catch {
    // A damaged canvas stays in the list and reports its error when opened.
    return "";
  }
}

async function parseFile(path: string, file: string, signal: AbortSignal) {
  const text = await readFile(file, { encoding: "utf8", signal });
  if (path.endsWith(".canvas")) {
    const entry: AtlasEntry = { path, kind: "canvas", title: basename(path, ".canvas") };
    return { entry, text: canvasText(text) };
  }
  const { meta, body, valid } = await filePage(path, file, text);
  const excerpt = pageExcerpt(body);
  const entry = AtlasEntrySchema.parse({
    ...meta,
    path,
    kind: "page",
    // The page may carry a key of its own by this name.
    excerpt: excerpt || undefined,
  });
  // A page with an invalid header is listed, but a move must not try to rewrite its links.
  return { entry, text: body, ...(valid ? { links: pageLinks(path, body) } : {}) };
}

export async function scan(
  root: string,
  space: LocalAtlasSpace,
  signal: AbortSignal,
  parsed: ParsedFiles = new Map(),
) {
  const exists = existsSync(checkedPath(root));
  const catalog = new Catalog({ space, root, exists, entries: [] });
  async function visit(folder?: string) {
    for (const item of await children(checkedPath(root, folder))) {
      signal.throwIfAborted();
      const path = folder ? `${folder}/${item.name}` : item.name;
      if (item.isDirectory()) {
        if (folder === "boards" && existsSync(checkedPath(root, `${path}/board.json`))) {
          // A damaged board stays in the list under its folder name and reports its error when opened.
          const board = await boardMeta(root, path, signal).catch(() => undefined);
          signal.throwIfAborted();
          catalog.entries.push({
            path,
            kind: "board",
            title: board?.name ?? item.name,
            ...(board ? { updated: board.updatedAt } : {}),
            ...(board?.icon === undefined ? {} : { icon: board.icon }),
          });
        } else {
          const title = (space === "personal" && PRODUCTS.get(path)) || item.name;
          catalog.entries.push({ path, kind: "folder", title });
          await visit(path);
        }
      } else if (item.isFile() && (path.endsWith(".canvas") || path.endsWith(".md"))) {
        const file = checkedPath(root, path);
        // Taken before the read: a write in between changes the stamp and is read next time.
        const { ino, ctimeMs, size } = await stat(file);
        const stamp = `${ino}:${ctimeMs}:${size}`;
        let known = parsed.get(path);
        if (known?.stamp !== stamp) {
          known = { stamp, ...(await parseFile(path, file, signal)) };
          parsed.set(path, known);
        }
        catalog.entries.push(known.entry);
        catalog.documents.set(path, known.text);
        if (known.links) {
          catalog.pages.set(path, known.links);
          for (const name of pageNames(known.entry)) catalog.names.set(name, path);
        }
      }
    }
  }
  if (exists) await visit();
  for (const path of parsed.keys()) if (!catalog.documents.has(path)) parsed.delete(path);
  return catalog;
}
