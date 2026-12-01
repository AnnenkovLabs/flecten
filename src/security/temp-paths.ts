import { tmpdir } from "node:os";
import { posix, resolve, win32 } from "node:path";
import { canonicalPath } from "../util/canonical-path";
import type { PermissionRule } from "./types";

export interface DefaultTempPathsOptions {
  platform?: NodeJS.Platform;
  env?: Record<string, string | undefined>;
  tmpdir?: () => string;
  canonical?: (path: string) => string;
}

function trimTrailingSeparator(path: string, separator: "/" | "\\"): string {
  if (separator === "/") {
    let end = path.length;
    while (end > 1 && path[end - 1] === "/") end -= 1;
    return path.slice(0, end);
  }
  let end = path.length;
  while (end > 3 && (path[end - 1] === "\\" || path[end - 1] === "/")) end -= 1;
  return path.slice(0, end);
}

/** Canonical OS temp roots (Linux /tmp, macOS /private/tmp & TMPDIR, Windows %TEMP%/%TMP%). */
export function defaultTempPaths(options: DefaultTempPathsOptions = {}): string[] {
  const platform = options.platform ?? process.platform;
  const env = options.env ?? process.env;
  const hostMatch = platform === process.platform;
  const resolveCanonical =
    options.canonical ?? (hostMatch ? (path: string) => canonicalPath(path) : undefined);

  const candidates: string[] = [];
  const push = (value: string | undefined): void => {
    const trimmed = value?.trim();
    if (!trimmed) return;
    candidates.push(trimmed);
  };

  if (options.tmpdir) push(options.tmpdir());
  else if (hostMatch) push(tmpdir());

  if (platform === "win32") {
    push(env.TEMP);
    push(env.TMP);
  } else if (platform === "darwin") {
    push(env.TMPDIR);
    push("/tmp");
    push("/private/tmp");
  } else {
    push(env.TMPDIR);
    push("/tmp");
  }

  const seen = new Set<string>();
  const roots: string[] = [];
  const add = (raw: string): void => {
    const normalized =
      platform === "win32"
        ? trimTrailingSeparator(win32.normalize(raw), "\\")
        : trimTrailingSeparator(hostMatch ? resolve(raw) : posix.normalize(raw), "/");
    if (!normalized) return;
    const key = platform === "win32" ? normalized.toLowerCase() : normalized;
    if (seen.has(key)) return;
    seen.add(key);
    roots.push(normalized);
  };

  for (const candidate of candidates) {
    add(candidate);
    if (resolveCanonical) add(resolveCanonical(candidate));
  }
  return roots;
}

export function defaultTempPermissionRules(
  options: DefaultTempPathsOptions = {},
): PermissionRule[] {
  return defaultTempPaths(options).map((pathPrefix) => ({
    action: "external_path",
    pathPrefix,
    policy: "allow",
    note: "Default OS temporary directory",
  }));
}
