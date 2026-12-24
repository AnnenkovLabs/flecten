import { existsSync, lstatSync, readlinkSync, statSync } from "node:fs";
import { dirname, isAbsolute, resolve } from "node:path";
import { canonicalExistingPath, canonicalPath } from "../util/canonical-path";
import { permissionPath } from "./permission-request-key";
import {
  DEFAULT_PROTECTED_READ_PREFIXES,
  DEFAULT_PROTECTED_WRITE_PREFIXES,
  movedBrowserFolders,
} from "./sandbox";

export interface SandboxProtection {
  workspaceRoot: string;
  writablePaths?: readonly string[];
  readOnlyPaths?: string[];
  readDeniedPaths?: string[];
}

function isSymlink(path: string): boolean {
  try {
    return lstatSync(path).isSymbolicLink();
  } catch {
    return false;
  }
}

function resources(paths: readonly string[], root: string): string[] {
  const result = new Set<string>();
  for (const path of paths) {
    const full = permissionPath(path, root);
    result.add(full);
    if (existsSync(full)) {
      try {
        result.add(canonicalExistingPath(full));
      } catch (error) {
        // macOS refuses to resolve places such as /private/var/root; the path itself is protected.
        const code = (error as NodeJS.ErrnoException).code;
        if (code !== "EACCES" && code !== "EPERM") throw error;
      }
    } else if (isSymlink(full)) {
      try {
        const target = readlinkSync(full);
        const resolved = isAbsolute(target) ? target : resolve(dirname(full), target);
        result.add(canonicalPath(resolved));
      } catch {}
    }
  }
  return [...result];
}

/** Resolve protected symlinks on each spawn, rather than trusting a startup snapshot. */
export function sandboxProtection(policy: SandboxProtection): {
  readOnly: string[];
  readDenied: string[];
} {
  const roots = [policy.workspaceRoot, ...(policy.writablePaths ?? [])];
  return {
    readOnly: [
      ...new Set([
        ...roots.flatMap((root) => resources(DEFAULT_PROTECTED_WRITE_PREFIXES, root)),
        ...resources(policy.readOnlyPaths ?? [], policy.workspaceRoot),
      ]),
    ],
    readDenied: [
      ...new Set([
        ...roots.flatMap((root) => resources(DEFAULT_PROTECTED_READ_PREFIXES, root)),
        ...resources(
          [...movedBrowserFolders(), ...(policy.readDeniedPaths ?? [])],
          policy.workspaceRoot,
        ),
      ]),
    ],
  };
}

function bwrapMountTarget(path: string): string | undefined {
  if (!existsSync(path)) return undefined;
  // bwrap refuses to bind-mount directly onto a symlink destination; protect its canonical target.
  const target = isSymlink(path) ? canonicalExistingPath(path) : path;
  if (!existsSync(target) || isSymlink(target)) return undefined;
  return target;
}

/** `writableAgain` are folders inside a read-only place that stay writable (a line's /var/tmp). */
export function bubblewrapProtectionArgs(
  policy: SandboxProtection,
  writableAgain: readonly string[] = [],
): string[] {
  const protection = sandboxProtection(policy);
  const args: string[] = [];
  const seenReadOnly = new Set<string>();
  const seenReadDenied = new Set<string>();
  // Read-only places that contain a writable folder come first, so the folder's own protected
  // files (a project's .git) are bound read-only again after it.
  const holdsWritable = (path: string) =>
    writableAgain.some((root) => root === path || root.startsWith(`${path}/`));
  const bindReadOnly = (path: string) => {
    const target = bwrapMountTarget(path);
    if (!target || seenReadOnly.has(target)) return;
    seenReadOnly.add(target);
    args.push("--ro-bind", target, target);
  };
  for (const path of protection.readOnly.filter(holdsWritable)) bindReadOnly(path);
  for (const path of writableAgain) {
    const target = bwrapMountTarget(path);
    if (target && [...seenReadOnly].some((root) => target.startsWith(`${root}/`)))
      args.push("--bind", target, target);
  }
  for (const path of protection.readOnly.filter((path) => !holdsWritable(path))) bindReadOnly(path);
  for (const path of protection.readDenied) {
    const target = bwrapMountTarget(path);
    if (!target || seenReadDenied.has(target)) continue;
    seenReadDenied.add(target);
    if (statSync(target).isDirectory()) args.push("--tmpfs", target, "--remount-ro", target);
    else args.push("--ro-bind", "/dev/null", target);
  }
  return args;
}
