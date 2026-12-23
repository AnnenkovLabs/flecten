import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join, resolve } from "node:path";
import { projectPaths } from "../store/paths";
import { SandboxError } from "./error";
import { git, locateRepo, mustGit, type Repo } from "./git";
import { copyIncluded } from "./include";
import { leasePorts, PORT_BLOCK, releasePorts } from "./ports";
import { newSandboxId, type SandboxRecord, SandboxRegistry } from "./registry";
import { loadSandboxConfig, runSetup } from "./setup";
import {
  applyPatch,
  commitWorktree,
  comparable,
  createWorktree,
  ensureExcluded,
  listCheckouts,
  mergedInto,
  removeWorktree,
  sandboxPatch,
  type Worktree,
  type WorktreeStatus,
  worktreeStatus,
} from "./worktree";

export interface SandboxManagerOptions {
  /** Folder of the project; its state folder keeps the sandbox records. */
  project: string;
  /** Folder for worktrees; by default one per repository under the user's home. */
  root?: string | undefined;
  /** Folder of the port leases, shared by every project of the user. */
  ports?: string | undefined;
  /** Setup commands of a project run only when the project is trusted. */
  trusted?: (() => boolean) | undefined;
}

export interface SandboxCreated extends SandboxRecord {
  /** Files copied from the checkout by the include list. */
  copied: number;
}

export interface SandboxView extends SandboxRecord {
  /** Absent when the worktree folder is gone. */
  status?: WorktreeStatus;
}

export type SandboxFinish =
  | { kept: false }
  | { kept: true; record: SandboxRecord; status: WorktreeStatus };

export type SandboxApply =
  | { applied: true; files: number }
  | { applied: false; reason: "no_changes" | "conflict"; detail?: string };

/** Worktrees and port leases of the user. `FLECTEN_SANDBOX_HOME` moves them, for tests and CI. */
function sandboxHome(): string {
  const override = process.env.FLECTEN_SANDBOX_HOME?.trim();
  return override ? override : join(homedir(), ".flecten");
}

function treeOf(record: SandboxRecord): Worktree {
  return { path: record.path, branch: record.branch, base: record.base };
}

function repoOf(record: SandboxRecord): Pick<Repo, "top" | "commonDir"> {
  return { top: record.repo, commonDir: record.commonDir };
}

/** What a command started for a sandbox finds in its environment. */
export function sandboxEnvironment(record: SandboxRecord): Record<string, string> {
  return {
    FLECTEN_SANDBOX: record.id,
    FLECTEN_SANDBOX_PATH: record.path,
    FLECTEN_ROOT_PATH: record.repo,
    FLECTEN_PORT: String(record.port),
    FLECTEN_PORT_COUNT: String(PORT_BLOCK),
    PORT: String(record.port),
  };
}

/**
 * Sandboxes of one project: a git worktree on its own branch with its own block of ports.
 * The manager keeps nothing in memory, so any number of them may serve the same project.
 *
 * Worktrees live outside the repository by default. A tree nested in the project would be
 * picked up by test runners, bundlers and file watchers started from the project root.
 */
export class SandboxManager {
  readonly #project: string;
  readonly #registry: SandboxRegistry;
  readonly #ports: string;
  readonly #root: string | undefined;
  readonly #trusted: () => boolean;

  constructor(options: SandboxManagerOptions) {
    this.#project = options.project;
    this.#registry = new SandboxRegistry(join(projectPaths(options.project).flecten, "sandboxes"));
    this.#ports = options.ports ?? join(sandboxHome(), "ports");
    this.#root = options.root;
    this.#trusted = options.trusted ?? (() => false);
  }

  /** Cuts a sandbox from the commit the checkout is on, or from `base`. */
  async create(input: {
    owner: SandboxRecord["owner"];
    base?: string;
    id?: string;
    /** A branch of the caller's choice, which removal then keeps. */
    branch?: string;
    keepBranch?: boolean;
    config?: readonly string[];
  }): Promise<SandboxCreated> {
    const repo = await locateRepo(this.#project);
    const id = input.id ?? newSandboxId();
    const port = await leasePorts(this.#ports, id);
    let tree: Worktree & { existed: boolean };
    try {
      tree = await createWorktree(repo, {
        id,
        root: this.#rootFor(repo),
        ...(input.base === undefined ? {} : { base: input.base }),
        ...(input.branch === undefined ? {} : { branch: input.branch }),
        ...(input.config === undefined ? {} : { config: input.config }),
      });
    } catch (error) {
      await releasePorts(this.#ports, port);
      throw error;
    }
    const record: SandboxRecord = {
      id,
      path: tree.path,
      branch: tree.branch,
      base: tree.base,
      repo: repo.top,
      commonDir: repo.commonDir,
      port,
      createdAt: Date.now(),
      owner: input.owner,
      state: "active",
      ...(input.keepBranch ? { keepBranch: true } : {}),
    };
    await this.#registry.save(record);
    try {
      const copied = await copyIncluded(repo, tree.path);
      await this.#setup(repo, record);
      return { ...record, copied };
    } catch (error) {
      // Nothing of value is in a sandbox that never became usable.
      await this.#drop({ ...record, keepBranch: tree.existed }).catch(() => undefined);
      throw error;
    }
  }

  /**
   * Takes a worktree of the repository into the sandboxes, so a chat can work in it. One the
   * user made stays theirs: nothing of it is ever removed or committed here.
   */
  async adopt(input: { owner: SandboxRecord["owner"]; path: string }): Promise<SandboxRecord> {
    const repo = await locateRepo(this.#project);
    const wanted = await comparable(resolve(this.#project, input.path));
    const [checkouts, records] = await Promise.all([listCheckouts(repo), this.#registry.list()]);
    let found: string | undefined;
    for (const item of checkouts) {
      if ((await comparable(item.path)) === wanted) found = item.path;
    }
    if (!found || !existsSync(found))
      throw new SandboxError(
        "unknown_sandbox",
        `${input.path} is not a worktree of this repository. worktree_list shows them.`,
      );
    if (wanted === (await comparable(repo.top)))
      throw new SandboxError("unknown_sandbox", `${input.path} is the project folder itself.`);
    for (const record of records) {
      if ((await comparable(record.path)) !== wanted) continue;
      const holder = record.owner.sessionId;
      if (holder && holder !== input.owner.sessionId)
        throw new SandboxError("has_changes", `Another chat works in ${found}.`);
      const bound: SandboxRecord = { ...record, owner: input.owner };
      await this.#registry.save(bound);
      return bound;
    }
    const id = newSandboxId();
    const port = await leasePorts(this.#ports, id);
    await ensureExcluded(repo.commonDir);
    const [head, branch] = await Promise.all([
      mustGit(found, ["rev-parse", "HEAD"]),
      git(found, ["symbolic-ref", "--short", "--quiet", "HEAD"]),
    ]);
    const record: SandboxRecord = {
      id,
      path: found,
      branch: branch.stdout.trim() || "HEAD",
      base: head.trim(),
      repo: repo.top,
      commonDir: repo.commonDir,
      port,
      createdAt: Date.now(),
      owner: input.owner,
      state: "active",
      external: true,
    };
    await this.#registry.save(record);
    return record;
  }

  /** Lets a chat go: the sandbox stays, and no chat works in it. */
  async release(sessionId: string): Promise<SandboxRecord | undefined> {
    const record = await this.forSession(sessionId);
    if (!record) return undefined;
    const { sessionId: _gone, ...owner } = record.owner;
    const released: SandboxRecord = { ...record, owner };
    await this.#registry.save(released);
    return released;
  }

  /**
   * Ends the work in a sandbox. One that changed nothing disappears; otherwise everything in
   * it is committed on its branch and it stays until someone removes it.
   */
  async finish(id: string, message: string): Promise<SandboxFinish> {
    const record = await this.#must(id);
    const tree = treeOf(record);
    const before = await worktreeStatus(tree);
    if (before.dirty === 0 && before.commits === 0) {
      await this.#drop(record);
      return { kept: false };
    }
    if (before.dirty > 0) await commitWorktree(tree, message);
    const finished: SandboxRecord = { ...record, state: "finished" };
    await this.#registry.save(finished);
    await releasePorts(this.#ports, record.port);
    return { kept: true, record: finished, status: await worktreeStatus(tree) };
  }

  /**
   * Brings the work of a sandbox into the working tree of the checkout as uncommitted
   * changes, whole or not at all. A conflict changes nothing.
   */
  async apply(id: string): Promise<SandboxApply> {
    const record = await this.#must(id);
    if (record.external)
      throw new SandboxError(
        "git_failed",
        `${record.path} is your own worktree: merge its branch ${record.branch} instead.`,
      );
    const tree = treeOf(record);
    await commitWorktree(tree, `flecten: sandbox ${id}`);
    const patch = await sandboxPatch(tree);
    if (patch.length === 0) return { applied: false, reason: "no_changes" };
    const conflict = await applyPatch(repoOf(record), patch);
    if (conflict !== undefined) return { applied: false, reason: "conflict", detail: conflict };
    await this.#registry.save({ ...record, applied: true });
    return { applied: true, files: (await worktreeStatus(tree)).files };
  }

  /** Whether `remove` would take it without `force`: nothing in it exists only there. */
  async removable(id: string): Promise<boolean> {
    const record = await this.#must(id);
    const status = await this.#status(record);
    return status === undefined || this.#disposable(record, status);
  }

  /** Removes a sandbox. Work that exists nowhere else needs `force`. */
  async remove(id: string, options: { force?: boolean } = {}): Promise<void> {
    const record = await this.#must(id);
    const status = await this.#status(record);
    const forced = options.force === true;
    if (status && !forced && !(await this.#disposable(record, status))) {
      throw new SandboxError(
        "has_changes",
        `Sandbox ${id} holds work that is nowhere else: ${status.commits} commit(s) on ${record.branch} and ${status.dirty} uncommitted path(s). Apply or merge it first, or remove it with force.`,
      );
    }
    // Without the folder nobody can tell what the branch holds, so the branch stays.
    await this.#drop(record, status === undefined && !forced);
  }

  async list(): Promise<SandboxView[]> {
    const views: SandboxView[] = [];
    for (const record of await this.#registry.list()) {
      const status = await this.#status(record);
      views.push(status ? { ...record, status } : record);
    }
    return views;
  }

  /** The sandbox a chat works in, when it has one and its folder still exists. */
  async forSession(sessionId: string): Promise<SandboxRecord | undefined> {
    const records = await this.#registry.list();
    return records.find(
      (record) => record.owner.sessionId === sessionId && existsSync(record.path),
    );
  }

  /** Forgets sandboxes whose folder is gone, for example deleted by hand. Branches stay. */
  async reconcile(): Promise<number> {
    let dropped = 0;
    for (const record of await this.#registry.list()) {
      if (existsSync(record.path)) continue;
      await this.#drop(record, true).catch(() => undefined);
      dropped += 1;
    }
    return dropped;
  }

  #rootFor(repo: Repo): string {
    if (this.#root !== undefined) return this.#root;
    const key = createHash("sha256").update(repo.top).digest("hex").slice(0, 8);
    return join(sandboxHome(), "worktrees", `${basename(repo.top)}-${key}`);
  }

  async #must(id: string): Promise<SandboxRecord> {
    const record = await this.#registry.read(id);
    if (!record) throw new SandboxError("unknown_sandbox", `There is no sandbox ${id}.`);
    return record;
  }

  async #status(record: SandboxRecord): Promise<WorktreeStatus | undefined> {
    if (!existsSync(record.path)) return undefined;
    return worktreeStatus(treeOf(record)).catch(() => undefined);
  }

  async #disposable(record: SandboxRecord, status: WorktreeStatus): Promise<boolean> {
    // Forgetting a worktree the user made loses nothing of it.
    if (record.external) return true;
    if (status.dirty > 0) return false;
    if (status.commits === 0 || record.applied === true) return true;
    return mergedInto(repoOf(record), treeOf(record));
  }

  async #setup(repo: Repo, record: SandboxRecord): Promise<void> {
    if (!this.#trusted()) return;
    const config = await loadSandboxConfig(repo.top);
    if (!config || config.setup.length === 0) return;
    const result = await runSetup({
      commands: config.setup,
      cwd: record.path,
      env: sandboxEnvironment(record),
      timeoutMs: config.setupTimeoutSeconds * 1000,
    });
    if (!result.ok) {
      throw new SandboxError(
        "setup_failed",
        `Sandbox setup failed at "${result.command}": ${result.output || "no output"}`,
      );
    }
  }

  async #drop(record: SandboxRecord, keepBranch = false): Promise<void> {
    const keep = keepBranch || record.keepBranch === true;
    if (!record.external) await removeWorktree(repoOf(record), treeOf(record), keep);
    await releasePorts(this.#ports, record.port);
    await this.#registry.delete(record.id);
  }
}
