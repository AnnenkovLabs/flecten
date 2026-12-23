import { createHash } from "node:crypto";
import { statSync } from "node:fs";
import { isAbsolute, win32 } from "node:path";
import { canonicalPath } from "../util/canonical-path";
import type { RingLimits } from "./event-ring";
import { DaemonError } from "./problem";
import type { RuntimeSpawner } from "./runtime-process";
import {
  type OpenWorkspace,
  OpenWorkspaceSchema,
  type Retention,
  type WorkspaceInfo,
} from "./schema";
import { Workspace, type WorkspaceOptions } from "./workspace";

export interface RegistryOptions {
  home?: string;
  /** Folders of the linked Flecten server: their runtime is the link, not a child process. */
  server?: { spawn: RuntimeSpawner; home(): string | undefined };
  computers?: { spawn(location: string): RuntimeSpawner };
  epoch: string;
  retain: Retention;
  spawn: RuntimeSpawner;
  daemon?: WorkspaceOptions["daemon"];
  observe?(workspace: Workspace, message: Record<string, unknown>): void;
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
  #draining = false;

  constructor(options: RegistryOptions) {
    this.#options = options;
  }

  /** Opens a folder, or returns the workspace that already serves it. */
  open(input: unknown): Workspace {
    if (this.#draining) throw new DaemonError(503, "shutting_down", "the daemon is restarting");
    const parsed = OpenWorkspaceSchema.safeParse(input);
    if (!parsed.success) {
      throw new DaemonError(
        422,
        "invalid_workspace",
        "expected { cwd: string, projectless?: boolean }",
      );
    }
    const location = parsed.data.location === "local" ? undefined : parsed.data.location;
    const remote = location !== undefined;
    const computer = remote && location !== "server";
    let spawn = this.#options.spawn;
    if (location === "server") {
      if (!this.#options.server)
        throw new DaemonError(409, "command_refused", "This computer is not linked to a server.");
      spawn = this.#options.server.spawn;
    } else if (computer) {
      try {
        if (!this.#options.computers) throw new Error("Computers are unavailable.");
        spawn = this.#options.computers.spawn(location);
      } catch (error) {
        throw new DaemonError(
          409,
          "command_refused",
          String(error instanceof Error ? error.message : error),
        );
      }
    }
    if (remote && !(computer ? win32.isAbsolute(parsed.data.cwd) : isAbsolute(parsed.data.cwd)))
      throw new DaemonError(422, "invalid_workspace", "cwd must be an absolute path");
    const cwd = remote ? parsed.data.cwd : existingDirectory(parsed.data.cwd);
    const projectless = parsed.data.projectless ?? false;
    const id = workspaceId(remote ? `${location}:${cwd}` : cwd);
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
    const { epoch, retain, log, graceMs, ring, restartDelaysMs, server } = this.#options;
    const home = location === "server" ? server?.home() : this.#options.home;
    const workspace = new Workspace({
      id,
      cwd,
      projectless,
      epoch,
      retain: computer ? "clients" : cwd === home || remote ? "always" : retain,
      lines: !computer && cwd === home,
      ...(location ? { location } : {}),
      spawn,
      log,
      ...(this.#options.daemon ? { daemon: this.#options.daemon } : {}),
      ...(this.#options.observe ? { observe: this.#options.observe } : {}),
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

  /** `force` is for the daemon itself: the person can never remove the Lines home. */
  async close(id: string, force = false): Promise<boolean> {
    if (this.#draining) throw new DaemonError(503, "shutting_down", "the daemon is restarting");
    const workspace = this.#workspaces.get(id);
    if (workspace === undefined) return false;
    if (workspace.info().lines && !force)
      throw new DaemonError(409, "command_refused", "The Lines home cannot be removed.");
    this.#workspaces.delete(id);
    await workspace.close();
    return true;
  }

  announce(message: Record<string, unknown>): void {
    for (const workspace of this.#workspaces.values()) workspace.announce(message);
  }

  live(message: Record<string, unknown>, level: boolean) {
    const line = JSON.stringify(message);
    for (const workspace of this.#workspaces.values()) workspace.live(line, level);
  }

  /** Every folder served through the link, for when the link comes back or is removed. */
  remote(): Workspace[] {
    return [...this.#workspaces.values()].filter((workspace) => workspace.location === "server");
  }

  async busy() {
    const checks = await Promise.allSettled(
      [...this.#workspaces.values()].map((workspace) => workspace.restartable()),
    );
    return checks.some((check) => check.status !== "fulfilled" || !check.value);
  }

  cancelRestart() {
    this.#draining = false;
    for (const workspace of this.#workspaces.values()) workspace.cancelRestart();
  }

  /** All workspaces agree to stop, or every workspace is released again. */
  async prepareRestart(): Promise<OpenWorkspace[]> {
    if (this.#draining) throw new DaemonError(409, "command_refused", "restart in progress");
    this.#draining = true;
    const all = [...this.#workspaces.values()];
    const initial = all.map((workspace) => workspace.info().pid);
    const checks = await Promise.allSettled(all.map((workspace) => workspace.prepareRestart()));
    if (
      checks.some(
        (check, index) =>
          check.status !== "fulfilled" || !check.value || all[index]?.info().pid !== initial[index],
      )
    ) {
      this.cancelRestart();
      throw new DaemonError(409, "command_refused", "wait for active workspaces to become idle");
    }
    return all
      .filter((workspace) => !workspace.location && workspace.info().state === "running")
      .map(({ cwd, projectless }) => ({ cwd, projectless }));
  }

  async closeAll(restarting = false): Promise<void> {
    const all = [...this.#workspaces.values()];
    this.#workspaces.clear();
    await Promise.all(all.map((workspace) => workspace.close(restarting)));
  }
}
