import { createHash } from "node:crypto";
import { statSync } from "node:fs";
import { isAbsolute } from "node:path";
import { canonicalPath } from "../util/canonical-path";
import type { RingLimits } from "./event-ring";
import { DaemonError } from "./problem";
import type { RuntimeSpawner } from "./runtime-process";
import { OpenWorkspaceSchema, type Retention, type WorkspaceInfo } from "./schema";
import { Workspace } from "./workspace";

export interface RegistryOptions {
  epoch: string;
  retain: Retention;
  spawn: RuntimeSpawner;
  log(line: string): void;
  graceMs?: number;
  ring?: RingLimits;
  restartDelaysMs?: readonly number[];
}

/** A stable address of a folder: the same canonical path always gives the same id. */
export function workspaceId(canonicalCwd: string): string {
  return `ws_${createHash("sha256").update(canonicalCwd).digest("hex").slice(0, 16)}`;
}

function existingDirectory(path: string): string {
  if (!isAbsolute(path) || path.includes("\0")) {
    throw new DaemonError(422, "invalid_workspace", "cwd must be an absolute path");
  }
  try {
    const canonical = canonicalPath(path);
    if (statSync(canonical).isDirectory()) return canonical;
  } catch {
    // Reported below with the same answer as a path that is not a directory.
  }
  throw new DaemonError(422, "invalid_workspace", "cwd is not an existing directory");
}

/** The workspaces of one daemon and the single cursor sequence their messages share. */
export class WorkspaceRegistry {
  readonly #workspaces = new Map<string, Workspace>();
  readonly #options: RegistryOptions;
  #cursor = 0;

  constructor(options: RegistryOptions) {
    this.#options = options;
  }

  /** Opens a folder, or returns the workspace that already serves it. */
  open(input: unknown): Workspace {
    const parsed = OpenWorkspaceSchema.safeParse(input);
    if (!parsed.success) {
      throw new DaemonError(
        422,
        "invalid_workspace",
        "expected { cwd: string, projectless?: boolean }",
      );
    }
    const cwd = existingDirectory(parsed.data.cwd);
    const projectless = parsed.data.projectless ?? false;
    const id = workspaceId(cwd);
    const existing = this.#workspaces.get(id);
    if (existing !== undefined) {
      if (existing.projectless !== projectless) {
        throw new DaemonError(
          409,
          "workspace_conflict",
          "the folder is already open in the other project mode",
        );
      }
      existing.open();
      return existing;
    }
    const { epoch, retain, spawn, log, graceMs, ring, restartDelaysMs } = this.#options;
    const workspace = new Workspace({
      id,
      cwd,
      projectless,
      epoch,
      retain,
      spawn,
      log,
      nextCursor: () => {
        this.#cursor += 1;
        return this.#cursor;
      },
      floor: this.#cursor,
      ...(graceMs === undefined ? {} : { graceMs }),
      ...(ring === undefined ? {} : { ring }),
      ...(restartDelaysMs === undefined ? {} : { restartDelaysMs }),
    });
    this.#workspaces.set(id, workspace);
    workspace.open();
    return workspace;
  }

  get(id: string): Workspace | undefined {
    return this.#workspaces.get(id);
  }

  list(): WorkspaceInfo[] {
    return [...this.#workspaces.values()].map((workspace) => workspace.info());
  }

  async close(id: string): Promise<boolean> {
    const workspace = this.#workspaces.get(id);
    if (workspace === undefined) return false;
    this.#workspaces.delete(id);
    await workspace.close();
    return true;
  }

  async closeAll(): Promise<void> {
    const all = [...this.#workspaces.values()];
    this.#workspaces.clear();
    await Promise.all(all.map((workspace) => workspace.close()));
  }
}
