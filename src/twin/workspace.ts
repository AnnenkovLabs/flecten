import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { installedBrowser } from "../browser/installed";
import { detectSandbox, type SandboxDetection } from "../security/os-sandbox";
import type { OsSandboxContext } from "../tools/types";
import { canonicalPath } from "../util/canonical-path";

/** Where one Twin agent looks and the only folder it may write. */
export interface TwinWorkspace {
  /** Project folder: the working directory of every command, always read-only. */
  cwd: string;
  /** Twin's own folder: notes, screenshots, browser profile. */
  desk: string;
  roots: readonly string[];
  env: Record<string, string>;
  /** Absent when this system cannot confine a shell; Twin then gets file tools only. */
  sandbox?: OsSandboxContext;
}

export interface TwinWorkspaceOptions {
  cwd: string;
  desk: string;
  /** Extra readable roots: the case library, the session folder, imported histories. */
  roots?: readonly string[];
  network: boolean;
  deniedPaths?: readonly string[];
  envAllowlist?: readonly string[];
  browser?: string | undefined;
  detection?: SandboxDetection;
}

/** A macOS app needs its whole bundle to start, any other browser the folder it sits in. */
function browserRoot(path: string): string {
  const real = canonicalPath(path);
  const bundle = real.indexOf(".app/");
  return bundle < 0 ? dirname(real) : real.slice(0, bundle + ".app".length);
}

/** The command that runs a script file: Bun itself, or the compiled agent acting as one. */
function scriptHost(): string {
  return Bun.isStandaloneExecutable
    ? `${process.execPath} --script-host`
    : `${process.execPath} run`;
}

export function twinWorkspace(options: TwinWorkspaceOptions): TwinWorkspace {
  const scratch = join(options.desk, "tmp");
  mkdirSync(scratch, { recursive: true, mode: 0o700 });
  const cwd = canonicalPath(options.cwd);
  const desk = canonicalPath(options.desk);
  const roots = [...new Set([cwd, ...(options.roots ?? []).map(canonicalPath)])];
  const detection = options.detection ?? detectSandbox();
  const browser = options.network ? (options.browser ?? installedBrowser()) : undefined;
  return {
    cwd,
    desk,
    roots,
    env: {
      TWIN_DESK: desk,
      TWIN_SCRIPT: scriptHost(),
      ...(browser ? { TWIN_BROWSER: browser } : {}),
    },
    ...(detection.kind === "none"
      ? {}
      : {
          sandbox: {
            enabled: true,
            isolated: true,
            allowNetwork: options.network,
            workspaceRoot: desk,
            envAllowlist: [...(options.envAllowlist ?? [])],
            readOnlyPaths: [
              ...roots,
              dirname(canonicalPath(process.execPath)),
              ...(browser ? [browserRoot(browser)] : []),
            ],
            readDeniedPaths: [...(options.deniedPaths ?? [])],
          },
        }),
  };
}
