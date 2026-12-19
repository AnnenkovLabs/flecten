import { existsSync, lstatSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { canonicalExistingPath } from "../util/canonical-path";
import { DEFAULT_PROTECTED_READ_PREFIXES } from "./sandbox";

export interface IsolatedSandboxOptions {
  workspaceRoot: string;
  cwd: string;
  allowNetwork: boolean;
  readOnlyPaths?: string[];
  readDeniedPaths?: string[];
  temporaryDirectory?: string;
  command: string;
  args: string[];
  home?: string;
}

/** Sockets that would hand a read-only process control of the host. */
const CONTROL_SOCKETS = ["/run/docker.sock", "/run/podman/podman.sock", "/var/run/docker.sock"];

function target(path: string): string | undefined {
  if (!existsSync(path)) return undefined;
  return canonicalExistingPath(path);
}

function mask(path: string): string[] {
  return statSync(path).isDirectory()
    ? ["--tmpfs", path, "--remount-ro", path]
    : ["--ro-bind", "/dev/null", path];
}

/** Protected project files and the caller's own deny list, resolved for every readable root. */
export function isolatedDeniedPaths(
  options: Pick<IsolatedSandboxOptions, "readOnlyPaths" | "readDeniedPaths" | "home">,
): string[] {
  const home = options.home ?? homedir();
  const denied = new Set<string>();
  for (const root of options.readOnlyPaths ?? [])
    for (const prefix of DEFAULT_PROTECTED_READ_PREFIXES)
      denied.add(prefix.startsWith("~/") ? join(home, prefix.slice(2)) : join(root, prefix));
  for (const path of options.readDeniedPaths ?? []) denied.add(path);
  return [...denied];
}

/**
 * A process that may look but not touch: the home folder disappears except for the listed
 * roots, every root is read-only, and only `workspaceRoot` and the scratch accept writes.
 * Host processes stay out of reach, because the sandbox has its own process namespace.
 */
export function buildIsolatedBubblewrapArgs(options: IsolatedSandboxOptions): string[] {
  const home = canonicalExistingPath(options.home ?? homedir());
  const args = [
    "--ro-bind",
    "/",
    "/",
    ...(options.temporaryDirectory
      ? ["--bind", options.temporaryDirectory, "/tmp"]
      : ["--tmpfs", "/tmp"]),
    "--tmpfs",
    home,
  ];
  if (existsSync("/run/user")) args.push("--tmpfs", "/run/user");
  for (const socket of CONTROL_SOCKETS) {
    const path = target(socket);
    if (path && !lstatSync(path).isDirectory()) args.push("--ro-bind", "/dev/null", path);
  }
  const seen = new Set<string>();
  for (const root of options.readOnlyPaths ?? []) {
    const path = target(root);
    if (!path || seen.has(path)) continue;
    seen.add(path);
    args.push("--ro-bind", path, path);
  }
  const masked = new Set<string>();
  for (const entry of isolatedDeniedPaths(options)) {
    const path = target(entry);
    // Only paths a readable root exposes exist in this view; the rest of home is already gone.
    if (!path || masked.has(path) || ![...seen].some((root) => path.startsWith(`${root}/`)))
      continue;
    masked.add(path);
    args.push(...mask(path));
  }
  args.push("--bind", options.workspaceRoot, options.workspaceRoot);
  args.push("--unshare-pid", "--proc", "/proc", "--dev", "/dev");
  if (!options.allowNetwork) args.push("--unshare-net");
  args.push("--chdir", options.cwd, "--die-with-parent", "--", options.command, ...options.args);
  return args;
}
