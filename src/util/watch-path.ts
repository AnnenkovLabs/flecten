import { type FSWatcher, type WatchOptions, watch } from "node:fs";

/**
 * Follows changes under `path`, or answers undefined where the system cannot: the path is gone, or
 * another program took every file watch there is. Nothing may stop working over a missing watch.
 */
export function watchPath(
  path: string,
  options: WatchOptions,
  onChange: (name: string | null) => void,
): FSWatcher | undefined {
  try {
    const watcher = watch(path, options, (_event, name) => onChange(name?.toString() ?? null));
    watcher.on("error", () => watcher.close());
    return watcher;
  } catch {
    return undefined;
  }
}
