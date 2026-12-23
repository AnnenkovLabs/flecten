import { existsSync } from "node:fs";
import { mkdir, readFile, rm } from "node:fs/promises";
import { dirname, posix } from "node:path";
import { AtlasCardSchema, type AtlasTrashItem, AtlasTrashItemSchema } from "../../shared/atlas";
import { atomicWrite } from "../util/atomic";
import { cardLocation } from "./boards";
import {
  AtlasError,
  checkedPath,
  children,
  locked,
  pageCompanion,
  renameWithCompanion,
  rootPath,
  segment,
} from "./files";
import { splitPage } from "./frontmatter";
import type { Space } from "./space";

function trashRoot(space: Space) {
  return rootPath(space.space === "personal" ? space.locks : space.proposals.state, "atlas-trash");
}

async function readItem(directory: string, signal: AbortSignal) {
  try {
    const text = await readFile(checkedPath(directory, "item.json"), { encoding: "utf8", signal });
    return AtlasTrashItemSchema.parse(JSON.parse(text));
  } catch {
    signal.throwIfAborted();
    return undefined;
  }
}

async function cardTitle(file: string, id: string, signal: AbortSignal) {
  try {
    const text = await readFile(file, { encoding: "utf8", signal });
    return AtlasCardSchema.shape.title.parse(splitPage(text).fields.title);
  } catch {
    signal.throwIfAborted();
    return id;
  }
}

export async function trash(space: Space, path: string, signal: AbortSignal) {
  const source = checkedPath(space.root, path);
  const deletedAt = new Date().toISOString();
  const id = `${deletedAt.replaceAll(":", "-")}-${crypto.randomUUID().slice(0, 8)}`;
  const directory = checkedPath(trashRoot(space), id);
  return locked(directory, space.locks, signal, () =>
    locked(source, space.locks, signal, async () => {
      if (!existsSync(source)) throw new AtlasError("not_found");
      const card = cardLocation(path);
      const entry = card
        ? { kind: "card", title: await cardTitle(source, card.id, signal) }
        : (await space.catalog(signal)).entries.find((item) => item.path === path);
      if (!entry) throw new AtlasError("not_found");

      const item = AtlasTrashItemSchema.parse({
        id,
        path,
        kind: entry.kind,
        title: entry.title,
        deletedAt,
      });
      const companion = item.kind === "page" ? pageCompanion(space.root, path) : undefined;
      const files = checkedPath(directory, "files");
      const target = checkedPath(files, path);
      const pair = companion
        ? { source: checkedPath(space.root, companion), target: checkedPath(files, companion) }
        : undefined;
      await atomicWrite(
        checkedPath(directory, "item.json"),
        JSON.stringify(item, null, 2),
        undefined,
        signal,
      );
      try {
        await mkdir(dirname(target), { recursive: true });
        await renameWithCompanion(source, target, signal, pair);
      } catch (error) {
        if (!existsSync(target) && (!pair || !existsSync(pair.target)))
          await rm(directory, { recursive: true, force: true });
        throw error;
      }
      space.changed(path);
      if (companion) space.changed(companion);
      return { id };
    }),
  );
}

export async function trashList(space: Space, signal: AbortSignal) {
  const root = checkedPath(trashRoot(space));
  const items: AtlasTrashItem[] = [];
  for (const directory of await children(root)) {
    signal.throwIfAborted();
    if (!directory.isDirectory()) continue;
    const item = await readItem(checkedPath(root, directory.name), signal);
    if (item) items.push(item);
  }
  return items.sort((a, b) => b.deletedAt.localeCompare(a.deletedAt));
}

export function restore(space: Space, id: string, signal: AbortSignal) {
  const directory = checkedPath(trashRoot(space), segment(id));
  return locked(directory, space.locks, signal, async () => {
    const item = await readItem(directory, signal);
    if (!item) throw new AtlasError("not_found");
    const files = checkedPath(directory, "files");
    const source = checkedPath(files, item.path);
    const companion = item.kind === "page" ? pageCompanion(files, item.path) : undefined;
    const card = item.kind === "card" ? cardLocation(item.path) : undefined;
    if (card && !existsSync(checkedPath(space.root, `${card.board}/board.json`)))
      throw new AtlasError("not_found");

    const extension = posix.extname(item.path);
    const name = item.path.slice(0, item.path.length - extension.length);
    for (let index = 1; ; index++) {
      const path = index === 1 ? item.path : `${name} ${index}${extension}`;
      const target = checkedPath(space.root, path);
      const nextCompanion = companion ? path.slice(0, -3) : undefined;
      const pair =
        companion && nextCompanion
          ? {
              source: checkedPath(files, companion),
              target: checkedPath(space.root, nextCompanion),
            }
          : undefined;
      const result = await locked(target, space.locks, signal, async () => {
        if (existsSync(target) || (pair && existsSync(pair.target))) {
          // A card's file is named by its id, so it cannot come back under another name.
          if (card) throw new AtlasError("exists");
          return undefined;
        }
        await mkdir(dirname(target), { recursive: true });
        await renameWithCompanion(source, target, signal, pair);
        space.changed(path);
        if (nextCompanion) space.changed(nextCompanion);
        await rm(directory, { recursive: true, force: true });
        return { path };
      });
      if (result) return result;
    }
  });
}
