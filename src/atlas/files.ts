import { createHash } from "node:crypto";
import { lstatSync, realpathSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { join, relative, sep, win32 } from "node:path";
import { AtlasPathSchema } from "../../shared/atlas";
import { withFileLock } from "../config/secrets";
import { renameWithRetry } from "../util/atomic";
import { canonicalPath } from "../util/canonical-path";

export class AtlasError extends Error {
  constructor(
    readonly code: "invalid_path" | "conflict" | "exists" | "not_found",
    readonly revision?: string | null,
  ) {
    super(code);
  }
}

export function revision(text: string) {
  return createHash("sha256").update(text).digest("hex");
}

export function segment(name: string) {
  if (
    !name ||
    name.startsWith(".") ||
    name.includes("/") ||
    name.includes("\\") ||
    name.includes("\0") ||
    win32.isAbsolute(name)
  )
    throw new AtlasError("invalid_path");
  return name;
}

export function validPath(path: string) {
  if (!AtlasPathSchema.safeParse(path).success || win32.isAbsolute(path))
    throw new AtlasError("invalid_path");
  for (const part of path.split("/")) segment(part);
  return path;
}

export function rootPath(parent: string, name: string) {
  return join(canonicalPath(parent), name);
}

export function checkedPath(root: string, path?: string) {
  let file = root;
  const parts = path === undefined ? [] : validPath(path).split("/");
  if (lstatSync(root, { throwIfNoEntry: false })?.isSymbolicLink())
    throw new AtlasError("invalid_path");
  for (const part of parts) {
    file = join(file, part);
    if (!lstatSync(file, { throwIfNoEntry: false })?.isSymbolicLink()) continue;
    try {
      const target = realpathSync.native(file);
      const inside = relative(root, target);
      if (!inside || win32.isAbsolute(inside) || inside.split(sep).some((p) => p.startsWith(".")))
        throw new AtlasError("invalid_path");
    } catch {
      throw new AtlasError("invalid_path");
    }
  }
  return file;
}

export function documentKind(path: string) {
  const [area, , folder] = validPath(path).split("/");
  if (area === "boards" && folder === "cards") throw new AtlasError("invalid_path");
  if (path.endsWith(".md")) return "page";
  if (path.endsWith(".canvas")) return "canvas";
  throw new AtlasError("invalid_path");
}

export function pageCompanion(root: string, path: string) {
  const companion = path.slice(0, -3);
  if (lstatSync(checkedPath(root, companion), { throwIfNoEntry: false })?.isDirectory())
    return companion;
}

export async function renameWithCompanion(
  source: string,
  target: string,
  signal: AbortSignal,
  companion?: { source: string; target: string },
) {
  await renameWithRetry(source, target, signal);
  if (!companion) return;
  try {
    await renameWithRetry(companion.source, companion.target, signal);
  } catch (error) {
    await renameWithRetry(target, source);
    throw error;
  }
}

export async function optionalText(path: string, signal: AbortSignal) {
  try {
    return await readFile(path, { encoding: "utf8", signal });
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw error;
  }
}

export async function children(path: string) {
  try {
    return (await readdir(path, { withFileTypes: true })).filter(
      (item) => !item.name.startsWith("."),
    );
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw error;
  }
}

// Keep the lock outside the tree. A failed compare-and-swap must not create an Atlas.
export function locked<T>(
  file: string,
  locks: string,
  signal: AbortSignal,
  task: () => Promise<T>,
) {
  const key = revision(canonicalPath(file));
  return withFileLock(join(locks, `.atlas-${key}.lock`), task, signal);
}
