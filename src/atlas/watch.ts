import { type FSWatcher, lstatSync } from "node:fs";
import { basename, dirname, sep } from "node:path";
import { AtlasPathSchema, type LocalAtlasSpace } from "../../shared/atlas";
import { watchPath } from "../util/watch-path";

export function watchSpace(
  root: string,
  space: LocalAtlasSpace,
  invalidate: () => void,
  emit: (space: LocalAtlasSpace, paths: string[]) => void,
) {
  const pending = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let parent: FSWatcher | undefined;
  let recursive: FSWatcher | undefined;
  let closed = false;
  function changed(path?: string) {
    if (closed) return;
    if (path && path.split("/").some((name) => name.startsWith("."))) return;
    if (path && AtlasPathSchema.safeParse(path).success) pending.add(path);
    invalidate();
    clearTimeout(timer);
    timer = setTimeout(() => {
      emit(space, [...pending]);
      pending.clear();
    }, 200);
    timer.unref();
  }
  function arm() {
    if (closed) return;
    parent?.close();
    recursive?.close();
    let target = root;
    while (!lstatSync(dirname(target), { throwIfNoEntry: false }) && target !== dirname(target))
      target = dirname(target);
    parent = watchPath(dirname(target), { persistent: false }, (name) => {
      if (name && name !== basename(target)) return;
      arm();
      changed();
    });
    if (lstatSync(root, { throwIfNoEntry: false })?.isDirectory()) {
      recursive = watchPath(root, { recursive: true, persistent: false }, (name) => {
        changed(name?.split(sep).join("/"));
      });
    }
  }
  arm();
  return {
    changed,
    close() {
      closed = true;
      clearTimeout(timer);
      recursive?.close();
      parent?.close();
    },
  };
}
