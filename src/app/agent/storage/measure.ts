import { lstat, readdir, statfs } from "node:fs/promises";
import { join } from "node:path";

export interface Size {
  bytes: number;
  files: number;
  /** The time limit ended the walk, so the real size is larger. */
  partial: boolean;
}

export const none = (): Size => ({ bytes: 0, files: 0, partial: false });

export function add(total: Size, more: Size): Size {
  total.bytes += more.bytes;
  total.files += more.files;
  total.partial ||= more.partial;
  return total;
}

const listed = (path: string) =>
  readdir(path).catch((error: NodeJS.ErrnoException) => {
    if (error.code === "ENOENT" || error.code === "ENOTDIR") return [];
    throw error;
  });

/** Bytes under `path`. Links are never followed; entries that vanish meanwhile are skipped. */
export async function measure(path: string, signal: AbortSignal, deadline: number): Promise<Size> {
  const total = none();
  const pending = [path];
  for (let next = pending.pop(); next !== undefined; next = pending.pop()) {
    signal.throwIfAborted();
    if (Date.now() > deadline) {
      total.partial = true;
      break;
    }
    const info = await lstat(next).catch(() => undefined);
    if (info?.isDirectory()) {
      const parent = next;
      for (const name of await listed(parent)) pending.push(join(parent, name));
    } else if (info?.isFile()) {
      total.bytes += info.size;
      total.files += 1;
    }
  }
  return total;
}

/** Names directly inside a real folder; a link in its place counts as empty. */
export async function entries(path: string): Promise<string[]> {
  const info = await lstat(path).catch(() => undefined);
  return info?.isDirectory() ? listed(path) : [];
}

export async function freeBytes(path: string): Promise<number> {
  const info = await statfs(path);
  return info.bavail * info.bsize;
}

export function bytes(value: number): string {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let size = value;
  let unit = 0;
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024;
    unit += 1;
  }
  return `${unit ? size.toFixed(1) : size} ${units[unit]}`;
}
