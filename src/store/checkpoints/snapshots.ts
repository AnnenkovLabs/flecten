import { existsSync } from "node:fs";
import { lstat } from "node:fs/promises";
import { join } from "node:path";
import { abortable } from "../../util/abort";
import { Mutex } from "../../util/mutex";
import { attributedPaths, nulInput, nulList } from "./git-formats";
import { findUserRepo, ShadowGit } from "./shadow-git";

export interface SnapshotLimits {
  /** Files above this size are not snapshotted; their changes are reported as a gap. */
  maxFileBytes: number;
  /** Paths per update-index call, so one call never holds the index lock for long. */
  chunkPaths: number;
  /** Oversized existing shadow storage is preserved and reported as unavailable. */
  maxShadowBytes: number;
  /** Initial indexing and each subsequent capture reject larger workspaces before hashing. */
  maxPaths: number;
  maxCaptureBytes: number;
  /** A background warm-up owns processes too; it cannot outlive this budget. */
  setupMs: number;
}

const LSTAT_BATCH = 256;
const MAX_SCAN_BYTES = 16 * 1024 * 1024;
const WORKSPACE_LIMIT = "workspace exceeds shell snapshot limits; open a narrower project folder";
const TIME_LIMIT = "file scan timed out";

export const DEFAULT_SNAPSHOT_LIMITS: SnapshotLimits = {
  maxFileBytes: 16 * 1024 * 1024,
  chunkPaths: 2000,
  maxShadowBytes: 1024 * 1024 * 1024,
  maxPaths: 50_000,
  maxCaptureBytes: 256 * 1024 * 1024,
  setupMs: 5000,
};

/** One captured state of the workspace. */
export interface Snapshot {
  tree: string;
  /**
   * Paths this tree may not reflect (too large, not a regular file, unreadable or out of time),
   * with `size:mtime` of what was on disk, so a later capture can tell whether they changed.
   */
  stale: ReadonlyMap<string, string>;
  /** Ignored files added for this capture only; `release` drops them from the index. */
  forced: readonly string[];
  tookMs: number;
}

export type SnapshotResult =
  | { ok: true; snapshot: Snapshot }
  | { ok: false; reason: string; tookMs: number };

export interface CaptureRequest {
  /** Epoch ms. The capture gives up instead of running past it. */
  deadline: number;
  /** Ignored files that must be captured too, as `rm -rf build` targets. */
  include?: readonly string[];
  /** Reuse the cached snapshot from the previous capture when no external scan is needed. */
  reusePrevious?: boolean;
}

/**
 * Workspace snapshots for shell checkpoints, independent of the user's git state. Each capture
 * asks git which files changed since the previous capture (stat cache in a private index) and
 * hashes only those, so the cost follows the change, not the size of the repository.
 */
export class WorkspaceSnapshots {
  readonly #git: ShadowGit;
  readonly #limits: SnapshotLimits;
  readonly #mutex = new Mutex();
  #ready: Promise<string | undefined> | undefined;
  #tree: string | undefined;
  #dirty = true;
  #lastSnapshot: Snapshot | undefined;

  markDirty(): void {
    this.#dirty = true;
    this.#lastSnapshot = undefined;
  }

  restoreCached(snapshot: Snapshot): void {
    if (snapshot.forced.length === 0) {
      this.#lastSnapshot = snapshot;
      this.#dirty = false;
    }
  }

  constructor(workTree: string, stateDir: string, limits: Partial<SnapshotLimits> = {}) {
    this.#git = new ShadowGit(workTree, stateDir);
    this.#limits = { ...DEFAULT_SNAPSHOT_LIMITS, ...limits };
  }

  get git(): ShadowGit {
    return this.#git;
  }

  /** Starts the one-time setup and first full capture in the background. */
  warm(): Promise<string | undefined> {
    this.#ready ??= this.#mutex
      .run(() => this.#setup())
      .catch((error: unknown) => {
        return error instanceof Error ? error.message : String(error);
      });
    return this.#ready;
  }

  async capture(request: CaptureRequest): Promise<SnapshotResult> {
    const started = Date.now();
    const failure = (reason: string): SnapshotResult => ({
      ok: false,
      reason,
      tookMs: Date.now() - started,
    });
    const wait = request.deadline - Date.now();
    const setup = await Promise.race([
      this.warm(),
      Bun.sleep(Math.max(0, wait)).then(() => "timeout" as const),
    ]);
    if (setup === "timeout") return failure("indexing workspace files");
    if (setup !== undefined) return failure(setup);
    const signal = AbortSignal.timeout(Math.max(1, request.deadline - Date.now()));
    return this.#mutex
      .run(async () => {
        const scan = await this.#scan(request.deadline);
        if (typeof scan === "string") return failure(scan);
        if (
          request.reusePrevious &&
          !request.include?.length &&
          !this.#dirty &&
          this.#lastSnapshot &&
          this.#lastSnapshot.forced.length === 0 &&
          scan.length === 0
        ) {
          return {
            ok: true,
            snapshot: { ...this.#lastSnapshot, tookMs: Date.now() - started },
          } satisfies SnapshotResult;
        }
        const forced = request.include?.length
          ? await this.#ignoredUnder(request.include, request.deadline, this.#limits.maxPaths + 1)
          : [];
        const updated = await this.#update(scan, request.deadline, forced);
        if (typeof updated === "string") {
          await this.#forceRemove(forced);
          return failure(updated);
        }
        const tree = await this.#writeTree(request.deadline);
        if (tree === undefined) {
          await this.#forceRemove(updated.forced);
          return failure("could not write snapshot");
        }
        const snapshot: Snapshot = {
          tree,
          stale: updated.stale,
          forced: updated.forced,
          tookMs: Date.now() - started,
        };
        if (updated.forced.length === 0) {
          this.#lastSnapshot = snapshot;
        }
        return {
          ok: true,
          snapshot,
        } satisfies SnapshotResult;
      }, signal)
      .catch((error: unknown) => {
        if (signal.aborted) return failure("snapshot timed out");
        throw error;
      });
  }

  /** Drops the ignored files a capture added, so the private index stays as small as git's. */
  async release(snapshot: Snapshot, deadline = Date.now() + 1500): Promise<void> {
    if (snapshot.forced.length === 0) return;
    const cleanup = this.#mutex.run(() => this.#forceRemove(snapshot.forced));
    await abortable(cleanup, AbortSignal.timeout(Math.max(1, deadline - Date.now())));
  }

  async #forceRemove(paths: readonly string[]): Promise<void> {
    if (paths.length === 0) return;
    await this.#git.run(["update-index", "--force-remove", "-z", "--stdin"], {
      input: nulInput(paths),
      deadline: Date.now() + 1500,
    });
    this.#dirty = true;
  }

  /** Ignored files under workspace-relative paths, up to `limit` entries. */
  async ignoredFiles(paths: readonly string[], limit: number, deadline: number): Promise<string[]> {
    return this.#mutex.run(() => this.#ignoredUnder(paths, deadline, limit));
  }

  async #setup(): Promise<string | undefined> {
    const deadline = Date.now() + this.#limits.setupMs;
    if (Date.now() >= deadline) return TIME_LIMIT;
    if (!(await this.#git.ensure(deadline))) return "git unavailable; shell snapshots disabled";
    if (await this.#oversized(deadline)) return WORKSPACE_LIMIT;
    const user = await findUserRepo(this.#git.workTree, "git", deadline);
    await this.#git.linkObjects(user ? join(user.commonDir, "objects") : undefined);
    await this.#git.writeExcludes(user?.commonDir, [
      "/.flecten/",
      "/.liquid/",
      "/.flecten-migration/",
      "/.flecten-scratch/",
    ]);
    await this.#git.clearLock();
    const userIndex = user ? join(user.gitDir, "index") : undefined;
    if (
      !existsSync(this.#git.indexFile) &&
      user &&
      !user.converts &&
      userIndex &&
      existsSync(userIndex) &&
      (await lstat(userIndex)).size <= MAX_SCAN_BYTES
    ) {
      await this.#git.seedIndex(userIndex);
      await this.#dropConverted(user.gitDir, deadline);
    }
    const scan = await this.#scan(deadline, true);
    if (typeof scan === "string") return scan;
    const updated = await this.#update(scan, deadline);
    if (typeof updated === "string") return updated;
    const tree = await this.#writeTree(deadline);
    if (tree === undefined) return "could not write snapshot";
    this.#lastSnapshot = { tree, stale: updated.stale, forced: [], tookMs: 0 };
    return undefined;
  }

  async #oversized(deadline: number): Promise<boolean> {
    const out = await this.#git.run(["count-objects", "-v"], { deadline });
    if (out.code !== 0) return false;
    for (const line of out.stdout.toString("utf8").split("\n")) {
      const [key, value] = line.split(": ");
      if (key === "size" && Number(value) * 1024 > this.#limits.maxShadowBytes) return true;
    }
    return false;
  }

  /**
   * A copied index entry is a valid cache only when git stored the file byte for byte. Entries
   * the user's attributes convert (line endings, LFS and other filters) are dropped and hashed raw.
   */
  async #dropConverted(userGitDir: string, deadline: number): Promise<void> {
    const listed = await this.#git.run(["ls-files", "-z"], {
      deadline,
      maxOutputBytes: MAX_SCAN_BYTES,
    });
    if (listed.code !== 0 || listed.truncated) return;
    const attrs = await this.#git.run(
      [
        "--git-dir",
        userGitDir,
        "check-attr",
        "-z",
        "--stdin",
        "text",
        "eol",
        "filter",
        "ident",
        "working-tree-encoding",
      ],
      { input: listed.stdout, deadline, maxOutputBytes: MAX_SCAN_BYTES },
    );
    const converted =
      attrs.code === 0 ? [...attributedPaths(attrs.stdout)] : nulList(listed.stdout);
    if (converted.length === 0) return;
    await this.#git.run(["update-index", "--force-remove", "-z", "--stdin"], {
      input: nulInput(converted),
      deadline,
    });
    this.#dirty = true;
  }

  /** Changed, deleted and new files relative to the private index, honoring .gitignore. */
  async #scan(deadline: number, cached = false): Promise<string[] | string> {
    const out = await this.#git.run(
      ["ls-files", "-z", ...(cached ? ["-c"] : []), "-m", "-d", "-o", "--exclude-standard"],
      { deadline, maxOutputBytes: MAX_SCAN_BYTES },
    );
    if (out.timedOut) return TIME_LIMIT;
    if (out.truncated) return WORKSPACE_LIMIT;
    if (out.code !== 0) return "could not list workspace files";
    const paths = [...new Set(nulList(out.stdout))];
    return paths.length > this.#limits.maxPaths ? WORKSPACE_LIMIT : paths;
  }

  async #ignoredUnder(
    paths: readonly string[],
    deadline: number,
    limit = 100_000,
  ): Promise<string[]> {
    const out = await this.#git.run(
      ["ls-files", "-z", "-o", "-i", "--exclude-standard", "--", ...paths],
      { deadline, maxOutputBytes: limit * 256 },
    );
    if (out.timedOut) return [];
    return nulList(out.stdout).slice(0, limit);
  }

  /** Hashes tracked and optional ignored paths into the index; oversized ignored paths degrade to stale. */
  async #update(
    paths: readonly string[],
    deadline: number,
    forced: readonly string[] = [],
  ): Promise<{ stale: Map<string, string>; forced: string[] } | string> {
    if (paths.length > this.#limits.maxPaths) return WORKSPACE_LIMIT;
    const stale = new Map<string, string>();
    const ready: string[] = [];
    const stamps = new Map<string, string>();
    let bytes = 0;
    for (let start = 0; start < paths.length; start += LSTAT_BATCH) {
      if (Date.now() >= deadline) return TIME_LIMIT;
      const batch = paths.slice(start, start + LSTAT_BATCH);
      const infos = await Promise.all(
        batch.map((path) =>
          path.endsWith("/") ? null : lstat(join(this.#git.workTree, path)).catch(() => null),
        ),
      );
      for (const [index, path] of batch.entries()) {
        const info = infos[index];
        if (info?.isFile()) bytes += info.size;
        if (bytes > this.#limits.maxCaptureBytes) return WORKSPACE_LIMIT;
        const stamp = info ? `${info.size}:${info.mtimeMs}` : "missing";
        stamps.set(path, stamp);
        if (path.endsWith("/")) stale.set(path, stamp);
        else if (info && (!info.isFile() || info.size > this.#limits.maxFileBytes)) {
          stale.set(path, stamp);
        } else ready.push(path);
      }
    }
    const seen = new Set(paths);
    const extra = forced.filter((path) => !seen.has(path));
    const indexedForced: string[] = [];
    for (let start = 0; start < extra.length; start += LSTAT_BATCH) {
      if (Date.now() >= deadline) {
        for (const path of extra.slice(start)) stale.set(path, "timeout");
        break;
      }
      const batch = extra.slice(start, start + LSTAT_BATCH);
      const infos = await Promise.all(
        batch.map((path) =>
          path.endsWith("/") ? null : lstat(join(this.#git.workTree, path)).catch(() => null),
        ),
      );
      for (const [index, path] of batch.entries()) {
        const info = infos[index];
        const stamp = info ? `${info.size}:${info.mtimeMs}` : "missing";
        stamps.set(path, stamp);
        const size = info?.isFile() ? info.size : 0;
        const overBudget =
          ready.length >= this.#limits.maxPaths || bytes + size > this.#limits.maxCaptureBytes;
        if (
          overBudget ||
          path.endsWith("/") ||
          (info && (!info.isFile() || info.size > this.#limits.maxFileBytes))
        ) {
          stale.set(path, stamp);
          continue;
        }
        bytes += size;
        ready.push(path);
        indexedForced.push(path);
      }
    }
    for (let start = 0; start < ready.length; start += this.#limits.chunkPaths) {
      const chunk = ready.slice(start, start + this.#limits.chunkPaths);
      if (Date.now() >= deadline) {
        for (const path of ready.slice(start)) stale.set(path, stamps.get(path) ?? "missing");
        break;
      }
      await this.#updateChunk(chunk, stamps, stale, deadline);
    }
    return { stale, forced: indexedForced };
  }

  async #updateChunk(
    chunk: readonly string[],
    stamps: ReadonlyMap<string, string>,
    stale: Map<string, string>,
    deadline: number,
  ): Promise<void> {
    if (chunk.length === 0) return;
    if (Date.now() >= deadline) {
      for (const path of chunk) stale.set(path, stamps.get(path) ?? "missing");
      return;
    }
    const out = await this.#git.run(["update-index", "--add", "--remove", "-z", "--stdin"], {
      input: nulInput(chunk),
      deadline,
    });
    if (out.code === 0 && !out.timedOut) {
      this.#dirty = true;
      return;
    }
    await this.#git.clearLock();
    if (out.timedOut || chunk.length === 1) {
      for (const path of chunk) stale.set(path, stamps.get(path) ?? "missing");
      return;
    }
    const mid = Math.floor(chunk.length / 2);
    await this.#updateChunk(chunk.slice(0, mid), stamps, stale, deadline);
    await this.#updateChunk(chunk.slice(mid), stamps, stale, deadline);
  }

  async #writeTree(deadline: number): Promise<string | undefined> {
    if (!this.#dirty && this.#tree !== undefined) return this.#tree;
    const out = await this.#git.run(["write-tree", "--missing-ok"], { deadline });
    if (out.code !== 0 || out.timedOut) return undefined;
    this.#tree = out.stdout.toString("utf8").trim();
    this.#dirty = false;
    return this.#tree;
  }
}
