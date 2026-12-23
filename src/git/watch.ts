import { type FSWatcher, watch } from "node:fs";
import { join } from "node:path";
import { gitDirs } from "./status";

export function watchGit(cwd: string, onChange: () => void): () => void {
  const watches: FSWatcher[] = [];
  const controller = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  function changed() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(onChange, 250);
  }
  function observe(path: string, recursive: boolean, names?: ReadonlySet<string>) {
    try {
      const watcher = watch(path, { recursive, persistent: false }, (_event, name) => {
        if (!names || name === null || names.has(name)) changed();
      });
      watcher.on("error", () => watcher.close());
      watches.push(watcher);
    } catch {
      // The folder may disappear when a worktree is removed.
    }
  }
  void gitDirs(cwd, { signal: controller.signal })
    .then((dirs) => {
      if (!dirs || controller.signal.aborted) return;
      observe(dirs.dir, false, new Set(["HEAD", "index", "packed-refs"]));
      if (dirs.common !== dirs.dir) observe(dirs.common, false, new Set(["packed-refs"]));
      observe(join(dirs.common, "refs"), true);
      if (dirs.common !== dirs.dir) observe(join(dirs.dir, "refs"), true);
    })
    .catch(() => undefined);
  return () => {
    controller.abort();
    if (timer) clearTimeout(timer);
    for (const watcher of watches) watcher.close();
  };
}
