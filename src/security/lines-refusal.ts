import { canonicalPath } from "../util/canonical-path";
import type { CriticalPaths } from "./critical-paths";
import { permissionPath } from "./permission-request-key";
import { DEFAULT_PROTECTED_READ_PREFIXES, DEFAULT_PROTECTED_WRITE_PREFIXES } from "./sandbox";
import type { PermissionAction, PermissionDecision, PermissionRequest } from "./types";

export const CLOSED_NOTE = "This location is always closed to Lines.";
export const READ_ONLY_NOTE = "System location: read only for Lines.";
export const PROJECT_NOTE = "Protected project file: read only for Lines.";

const unslashed = (prefixes: readonly string[]) => prefixes.filter((p) => !p.startsWith("~"));
const SECRET_NAMES = DEFAULT_PROTECTED_READ_PREFIXES.filter((name) => !name.includes("/"));

/**
 * Decides which paths a line may not touch: the critical places of this system, secret files by
 * name in every folder, and the protected files of every project the line can know of (the same
 * entries the sandbox protects in the current workspace). Pure and cheap: called per file.
 */
export function linesRefusal(
  paths: CriticalPaths,
  projects: () => string[],
  platform: NodeJS.Platform = process.platform,
) {
  // Windows is folded by `permissionPath`; macOS volumes ignore case by default.
  const fold = (value: string) => (platform === "darwin" ? value.toLowerCase() : value);
  const normal = (list: readonly string[]) =>
    list.flatMap((path) => {
      const plain = fold(permissionPath(path, "/"));
      try {
        const real = fold(permissionPath(canonicalPath(path), "/"));
        return plain === real ? [plain] : [plain, real];
      } catch {
        // macOS and Windows refuse to resolve some of these places; the name still protects them.
        return [plain];
      }
    });
  const closed = normal(paths.closed);
  const readOnly = normal(paths.readOnly);
  const writable = normal(paths.writable);
  const names = new Set(SECRET_NAMES.map(fold));
  const inside = (list: readonly string[], target: string) =>
    list.some(
      (root) => target === root || target.startsWith(root.endsWith("/") ? root : `${root}/`),
    );
  const protectedIn = (prefixes: readonly string[], rest: string) =>
    unslashed(prefixes).some((prefix) => {
      const name = fold(prefix);
      return rest === name || rest.startsWith(`${name}/`);
    });

  const why = (action: PermissionAction, path: string, cwd: string): string | undefined => {
    const absolute = permissionPath(path, cwd);
    const candidates = new Set([
      fold(absolute),
      fold(permissionPath(canonicalPath(absolute), cwd)),
    ]);
    for (const target of candidates) {
      if (inside(closed, target)) return CLOSED_NOTE;
      if (action !== "read" && action !== "write") continue;
      if (target.split("/").some((segment) => names.has(segment))) return CLOSED_NOTE;
      if (action === "write" && inside(readOnly, target) && !inside(writable, target))
        return READ_ONLY_NOTE;
      for (const project of projects()) {
        const root = fold(permissionPath(project, "/"));
        if (!target.startsWith(`${root}/`)) continue;
        const rest = target.slice(root.length + 1);
        if (protectedIn(DEFAULT_PROTECTED_READ_PREFIXES, rest)) return CLOSED_NOTE;
        if (action === "write" && protectedIn(DEFAULT_PROTECTED_WRITE_PREFIXES, rest))
          return PROJECT_NOTE;
      }
    }
    return undefined;
  };
  return (request: PermissionRequest, path: string): PermissionDecision | undefined => {
    const reason = why(request.action, path, request.cwd);
    return reason
      ? { policy: "deny", reason: `${request.tool} (${request.action}): ${reason}` }
      : undefined;
  };
}
