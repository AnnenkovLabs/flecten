import { AtlasBoardMetaSchema, type AtlasEntry } from "../../../../shared/atlas";
import { t } from "../i18n.svelte";
import type { LinesStore } from "../lines/store.svelte";
import { toast } from "../toast.svelte";
import { type AtlasSpace, api } from "./api";
import { newBoard } from "./boards";
import { DocumentBuffer } from "./document.svelte";
import { newPage } from "./frontmatter";
import { resolvePage } from "./links";
import type { AtlasStore } from "./store.svelte";
import {
  type AtlasNode,
  freePath,
  keyOf,
  movedPath,
  namedAfter,
  parentDir,
  safeName,
  trail,
  UNTITLED,
} from "./tree";

const paths = (atlas: AtlasStore, space: AtlasSpace, except?: string) =>
  atlas
    .entries(space)
    .map((e) => e.path)
    .filter((path) => path !== except && keyOf(path) !== keyOf(except ?? ""));

/** The file follows the title only while it is still named after it. */
const placeFor =
  (atlas: AtlasStore, space: AtlasSpace, title: string) => (path: string, old: string) =>
    namedAfter(path, old)
      ? freePath(parentDir(path), safeName(title), ".md", paths(atlas, space, path))
      : path;

export async function retitle(atlas: AtlasStore, title: string) {
  const doc = atlas.doc;
  if (!doc) return;
  try {
    const { space } = doc.location;
    await doc.rename(title || UNTITLED, placeFor(atlas, space, title || UNTITLED));
    await atlas.refresh(space);
  } catch (error) {
    atlas.fail(error);
  }
}

export async function rename(atlas: AtlasStore, space: AtlasSpace, node: AtlasNode, name: string) {
  const title = name.trim();
  if (!title || title === node.title) return;
  try {
    if (node.kind === "board") {
      if (atlas.board === node.path && atlas.boardReady)
        atlas.kanban.updateBoard(atlas.kanban.activeBoard.id, { name: title.slice(0, 80) });
      else {
        const board = await api("atlas.board.get", { space, path: node.path });
        const meta = AtlasBoardMetaSchema.parse({ ...board, name: title.slice(0, 80) });
        await api("atlas.board.save", { space, path: node.path, board: meta });
      }
    } else if (node.kind === "page") {
      const open = atlas.doc;
      if (open?.location.space === space && open.location.path === node.path)
        return await retitle(atlas, title);
      const data = await api("atlas.read", { space, path: node.path });
      const doc = new DocumentBuffer(data, node.title, () => {}, space);
      let target = node.path;
      const place = placeFor(atlas, space, title);
      await doc.rename(title, (path, old) => {
        target = place(path, old);
        return target;
      });
      if (doc.error) throw new Error(doc.error);
      // The open page may be one of the subpages that moved along.
      await follow(atlas, space, node.path, target);
    } else {
      const ext = node.kind === "canvas" ? ".canvas" : "";
      const dir = parentDir(node.path);
      const to = freePath(dir, safeName(title), ext, paths(atlas, space, node.path));
      await relocate(atlas, space, node.path, to);
    }
    await atlas.refresh(space);
  } catch (error) {
    atlas.fail(error);
  }
}

/** Retargets the open page when the file under it moved with `from`. */
async function follow(atlas: AtlasStore, space: AtlasSpace, from: string, to: string) {
  const doc = atlas.doc;
  if (!doc || doc.location.space !== space) return;
  const dir = movedPath(atlas.place.dir, from, to);
  if (doc.fresh && dir !== undefined) atlas.place = { dir };
  const next = movedPath(doc.location.path, from, to);
  if (next !== undefined) await doc.relocate(async () => next);
}

async function relocate(atlas: AtlasStore, space: AtlasSpace, from: string, to: string) {
  if (to === from) return;
  const doc = atlas.doc;
  const next = doc?.location.space === space ? movedPath(doc.location.path, from, to) : undefined;
  const move = () => api("atlas.move", { space, from, to });
  if (doc && next !== undefined && !doc.fresh) {
    await doc.relocate(async () => {
      await move();
      return next;
    });
  } else {
    await move();
    await follow(atlas, space, from, to);
  }
}

/** `dir` is the key of the page that takes it, or "" for the top level of the space. */
export async function move(atlas: AtlasStore, space: AtlasSpace, node: AtlasNode, dir: string) {
  if (node.kind === "board" || parentDir(node.path) === dir) return;
  if (dir === node.key || dir.startsWith(`${node.key}/`)) return;
  const file = node.path.slice(node.path.lastIndexOf("/") + 1);
  const ext = file.endsWith(".md") ? ".md" : file.endsWith(".canvas") ? ".canvas" : "";
  const stem = file.slice(0, file.length - ext.length);
  try {
    const to = freePath(dir, stem, ext, paths(atlas, space, node.path));
    await relocate(atlas, space, node.path, to);
    await atlas.refresh(space);
  } catch (error) {
    atlas.fail(error);
  }
}

/** Deletes at once; the toast and the Trash bring it back. */
export async function remove(atlas: AtlasStore, space: AtlasSpace, node: AtlasNode) {
  const current = atlas.current;
  const inside =
    atlas.space === space &&
    (current === node.key ||
      !!current?.startsWith(`${node.key}/`) ||
      !!(
        atlas.doc?.fresh &&
        (atlas.place.dir === node.key || atlas.place.dir.startsWith(`${node.key}/`))
      ));
  if (atlas.doc && !(await atlas.doc.flush())) return;
  try {
    // Leave first, so that nothing reads or writes the file while it goes.
    if (inside) {
      const parent = trail(atlas.forest[space] ?? [], node.key).at(-2);
      if (parent && parent.kind === "page") await atlas.openNode(parent, space);
      else await atlas.go("home");
    }
    const { id } = await api("atlas.delete", { space, path: node.path });
    await atlas.refresh(space);
    toast.show(t("Moved to trash"), {
      label: t("Undo"),
      run: () => void restore(atlas, space, id, true),
    });
  } catch (error) {
    atlas.fail(error);
  }
}

export async function restore(atlas: AtlasStore, space: AtlasSpace, id: string, open = false) {
  try {
    const { path } = await api("atlas.trash.restore", { space, id });
    await atlas.refresh(space);
    const entry = atlas.entries(space).find((e) => e.path === path);
    if (open && entry && entry.kind !== "folder") await atlas.open(entry, space);
    return true;
  } catch (error) {
    atlas.fail(error);
    return false;
  }
}

/** A subpage of the open page, for the editor; resolves to its link target. */
export async function subpage(atlas: AtlasStore, name: string) {
  const doc = atlas.doc;
  if (!doc) return;
  try {
    if (!(await doc.flush(true))) return;
    const { space, path } = doc.location;
    const title = name.trim().slice(0, 200) || UNTITLED;
    const file = freePath(keyOf(path), safeName(title), ".md", paths(atlas, space));
    await api("atlas.write", {
      space,
      path: file,
      text: newPage(title, "page"),
      expectedRevision: null,
    });
    await atlas.refresh(space);
    return keyOf(file);
  } catch (error) {
    atlas.fail(error);
  }
}

/** A picture pasted or dropped into `doc`: kept beside the page, returned as its address. */
export async function addImage(atlas: AtlasStore, doc: DocumentBuffer, file: File) {
  try {
    // A draft has no folder for the picture until it has a file.
    if (!(await doc.flush(true))) return;
    const data = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(file);
    });
    const { space, path } = doc.location;
    return (await api("atlas.image.add", { space, path, name: file.name, data })).name;
  } catch (error) {
    atlas.fail(error);
  }
}

export async function createBoard(atlas: AtlasStore, name: string, space = atlas.space) {
  try {
    const used = paths(atlas, space);
    const path = freePath("boards", safeName(name), "", used);
    const board = newBoard(name.slice(0, 80));
    await api("atlas.board.save", { space, path, board });
    await atlas.refresh(space);
    const entry = atlas.entries(space).find((e) => e.path === path);
    if (entry) await atlas.open(entry, space, "title");
  } catch (error) {
    atlas.fail(error);
  }
}

/** An empty page becomes a board or a canvas with its title, and leaves nothing behind. */
export async function replaceEmpty(atlas: AtlasStore, kind: "board" | "canvas", title: string) {
  const doc = atlas.doc;
  if (!doc) return;
  // The title still being typed goes to the new thing: with no open page its blur commits nothing.
  atlas.doc = undefined;
  const saved = (doc.fresh && !doc.saving) || (await doc.flush());
  doc.dispose();
  if (!saved) {
    atlas.doc = doc;
    return;
  }
  const { space, path } = doc.location;
  const written = !doc.fresh;
  const dir = atlas.place.dir;
  try {
    await atlas.go("home");
    if (written) await api("atlas.delete", { space, path });
    await atlas.refresh(space);
    if (kind === "board") return await createBoard(atlas, title || t("Board"), space);
    const file = freePath(dir, safeName(title), ".canvas", paths(atlas, space));
    const text = JSON.stringify({ nodes: [], edges: [] });
    await api("atlas.write", { space, path: file, text, expectedRevision: null });
    await atlas.refresh(space);
    const entry = atlas.entries(space).find((e) => e.path === file);
    if (entry) await atlas.open(entry, space);
  } catch (error) {
    atlas.fail(error);
  }
}

export async function setBoardIcon(atlas: AtlasStore, icon: string) {
  const { board: path, space } = atlas;
  if (!path || !atlas.boardReady) return;
  atlas.boardIcon = icon;
  try {
    const board = AtlasBoardMetaSchema.parse({
      ...atlas.kanban.activeBoard,
      icon: icon || undefined,
    });
    await api("atlas.board.save", { space, path, board });
    await atlas.refresh(space);
  } catch (error) {
    atlas.fail(error);
  }
}

/** The title when it names this page alone, else the path. */
export async function copyLink(atlas: AtlasStore, entry: AtlasEntry & { space: AtlasSpace }) {
  const same = resolvePage(atlas.pages, entry.title);
  const own = same?.space === entry.space && same.path === entry.path;
  try {
    await navigator.clipboard.writeText(`[[${own ? entry.title : keyOf(entry.path)}]]`);
    toast.show(t("Link copied"));
  } catch (error) {
    atlas.fail(error);
  }
}

export async function sendPage(
  atlas: AtlasStore,
  lines: LinesStore,
  space: AtlasSpace,
  node: AtlasNode,
  anchor: HTMLElement,
) {
  try {
    const open = atlas.doc?.location;
    const text =
      atlas.doc && open?.space === space && open.path === node.path
        ? atlas.doc.text
        : (await api("atlas.read", { space, path: node.path })).text;
    const context = { kind: "page" as const, path: node.path, title: node.title };
    lines.share = { anchor, context: { ...context, text } };
  } catch (error) {
    atlas.fail(error);
  }
}
