import { resolve } from "node:path";
import { isObject } from "../../util/json";

const PATCH_PREFIXES = [
  "*** Update File: ",
  "*** Add File: ",
  "*** Delete File: ",
  "*** Move to: ",
] as const;

function canonicalLockKey(rawPath: string, cwd: string): string {
  const abs = resolve(cwd, rawPath);
  return process.platform === "win32" ? abs.replaceAll("\\", "/").toLowerCase() : abs;
}

/** Extracts target file paths deterministically from known mutating file tools. */
export function extractToolMutationPaths(
  canonicalName: string,
  args: unknown,
): string[] | undefined {
  if (!isObject(args)) return undefined;
  if (["edit", "write", "notebook_edit"].includes(canonicalName)) {
    return typeof args.path === "string" && args.path.trim().length > 0 ? [args.path] : undefined;
  }
  // Files are created exclusively under a free name, so pictures can be made side by side.
  if (canonicalName === "generate_image") return [];
  if (canonicalName !== "apply_patch" || typeof args.patch !== "string") return undefined;
  const paths: string[] = [];
  for (const rawLine of args.patch.split("\n")) {
    const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;
    const prefix = PATCH_PREFIXES.find((item) => line.startsWith(item));
    const target = prefix ? line.slice(prefix.length).trim() : "";
    if (target.length > 0) paths.push(target);
  }
  return paths.length > 0 ? paths : undefined;
}

/** Per-path mutex pool: disjoint file paths run in parallel; exclusive waits for all path locks. */
export class PathMutexPool {
  readonly #active = new Set<string>();
  #exclusive = false;
  #exclusiveWaiters = 0;
  readonly #waiters: Array<() => void> = [];

  #wake(): void {
    for (const notify of this.#waiters.splice(0)) notify();
  }

  #wait(signal?: AbortSignal): Promise<void> {
    const err = () =>
      signal?.reason instanceof Error ? signal.reason : new Error("Operation aborted");
    if (signal?.aborted) return Promise.reject(err());
    return new Promise((resolveWait, rejectWait) => {
      const onNotify = () => {
        signal?.removeEventListener("abort", onAbort);
        resolveWait();
      };
      const onAbort = () => {
        const idx = this.#waiters.indexOf(onNotify);
        if (idx >= 0) this.#waiters.splice(idx, 1);
        rejectWait(err());
      };
      this.#waiters.push(onNotify);
      signal?.addEventListener("abort", onAbort, { once: true });
    });
  }

  async acquirePaths(
    paths: readonly string[],
    cwd = ".",
    signal?: AbortSignal,
  ): Promise<() => void> {
    const keys = [...new Set(paths.map((item) => canonicalLockKey(item, cwd)))].sort();
    while (this.#exclusive || this.#exclusiveWaiters > 0 || keys.some((k) => this.#active.has(k))) {
      await this.#wait(signal);
    }
    for (const key of keys) this.#active.add(key);
    let released = false;
    return () => {
      if (released) return;
      released = true;
      for (const key of keys) this.#active.delete(key);
      this.#wake();
    };
  }

  async acquireExclusive(signal?: AbortSignal): Promise<() => void> {
    this.#exclusiveWaiters += 1;
    try {
      while (this.#exclusive || this.#active.size > 0) await this.#wait(signal);
    } catch (error) {
      this.#exclusiveWaiters -= 1;
      this.#wake();
      throw error;
    }
    this.#exclusiveWaiters -= 1;
    this.#exclusive = true;
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.#exclusive = false;
      this.#wake();
    };
  }
}

export async function acquireToolLock<T>(
  pool: PathMutexPool,
  canonicalName: string,
  args: unknown,
  cwd: string,
  task: () => Promise<T>,
  signal?: AbortSignal,
): Promise<T> {
  const paths = extractToolMutationPaths(canonicalName, args);
  const release = paths
    ? await pool.acquirePaths(paths, cwd, signal)
    : await pool.acquireExclusive(signal);
  try {
    return await task();
  } finally {
    release();
  }
}
