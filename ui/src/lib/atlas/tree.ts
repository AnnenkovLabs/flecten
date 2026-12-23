import type { AtlasEntry } from "../../../../shared/atlas";

/** The title and file name of a page nobody named. The interface shows it translated. */
export const UNTITLED = "Untitled";

export interface AtlasNode {
  /** The folder this node owns: `x/a` for the page `x/a.md` and the folder `x/a/`. */
  key: string;
  /** What commands act on: the entry path. */
  path: string;
  kind: AtlasEntry["kind"];
  title: string;
  entry: AtlasEntry;
  children: AtlasNode[];
}

export const keyOf = (path: string) => (path.endsWith(".md") ? path.slice(0, -3) : path);
export const parentDir = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));
export const joinPath = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);

/** The group a node belongs to in the sidebar, in reading order. */
export function rank(node: AtlasNode) {
  if (node.kind === "board") return 2;
  if (node.kind === "canvas") return 3;
  return node.entry.type === "milestone" ? 1 : 0;
}

/** One tree per space: a page and the folder of its subpages are one node, boards sit at the root. */
export function buildTree(entries: AtlasEntry[], locale: string): AtlasNode[] {
  const nodes = new Map<string, AtlasNode>();
  for (const entry of entries) {
    if (entry.kind === "folder" && (entry.path === "boards" || nodes.has(entry.path))) continue;
    const key = keyOf(entry.path);
    const { path, kind, title } = entry;
    nodes.set(key, { key, path, kind, title, entry, children: [] });
  }
  const roots: AtlasNode[] = [];
  for (const node of nodes.values()) {
    const parent = node.kind === "board" ? undefined : nodes.get(parentDir(node.key));
    (parent?.children ?? roots).push(node);
  }
  // Kinds keep together, so the list reads as groups: pages, milestones, boards, canvases.
  const collator = new Intl.Collator(locale, { numeric: true, sensitivity: "base" });
  const sort = (list: AtlasNode[]) => {
    list.sort((a, b) => rank(a) - rank(b) || collator.compare(a.title, b.title));
    for (const node of list) sort(node.children);
    return list;
  };
  return sort(roots);
}

/** The ancestors of a node and the node itself; empty when there is none. */
export function trail(nodes: AtlasNode[], key: string): AtlasNode[] {
  for (const node of nodes) {
    if (node.key === key) return [node];
    const below = trail(node.children, key);
    if (below.length) return [node, ...below];
  }
  return [];
}

// Separators, characters Windows refuses, and the ones that would break a [[wiki link]].
const BANNED = new Set(["/", "\\", ":", "*", "?", '"', "<", ">", "|", "#", "[", "]", "^"]);
const DEVICES = new Set([
  "CON",
  "PRN",
  "AUX",
  "NUL",
  ...[1, 2, 3, 4, 5, 6, 7, 8, 9].flatMap((n) => [`COM${n}`, `LPT${n}`]),
]);

/** A title as a file name: filtered by character, never hidden, never empty. */
export function safeName(title: string) {
  const kept = [...title].map((c) => (BANNED.has(c) || c.charCodeAt(0) < 32 ? " " : c)).join("");
  let name = [...kept.split(" ").filter(Boolean).join(" ")].slice(0, 100).join("").trim();
  while (name.startsWith(".")) name = name.slice(1).trim();
  while (name.endsWith(".")) name = name.slice(0, -1).trim();
  if (DEVICES.has(name.split(".")[0]?.toUpperCase() ?? "")) name = `${name} page`;
  return name || UNTITLED;
}

/** `dir/name.ext`, or `name 2`, `name 3` when a file or a folder already has the name. */
export function freePath(dir: string, name: string, ext: string, paths: Iterable<string>) {
  const used = new Set(Array.from(paths, (path) => keyOf(path).toLowerCase()));
  for (let n = 1; ; n++) {
    const path = joinPath(dir, n === 1 ? name : `${name} ${n}`) + ext;
    if (!used.has(keyOf(path).toLowerCase())) return path;
  }
}

/** Whether the file still carries the name its title gave it, so a rename may move it. */
export function namedAfter(path: string, title: string) {
  const file = path.slice(path.lastIndexOf("/") + 1);
  const stem = file.slice(0, file.lastIndexOf("."));
  const base = safeName(title);
  if (stem === base) return true;
  const number = stem.slice(base.length + 1);
  return stem.startsWith(`${base} `) && String(Math.trunc(Number(number))) === number;
}

/** Where `path` is after `from` moved to `to`; a page takes its subpage folder along. */
export function movedPath(path: string, from: string, to: string) {
  if (path === from) return to;
  const folder = keyOf(from);
  if (path === folder) return keyOf(to);
  if (path.startsWith(`${folder}/`)) return keyOf(to) + path.slice(folder.length);
}
