import { randomUUID } from "node:crypto";
import { readFileSync, rmSync } from "node:fs";
import { link, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import { migrateDataDirectory } from "../config/data-directory";
import { ProjectLockedError } from "../errors";
import { projectPaths } from "../store/paths";
import { renameWithRetry } from "../util/atomic";
import { isObject } from "../util/json";

/** How long a starting core waits for the previous core of the project to let go, in ms. */
export const LOCK_WAIT_MS = 5_000;
const POLL_MS = 100;

/** The project folder takes no lock file: the core runs unlocked rather than not at all. */
const UNLOCKABLE = new Set(["EACCES", "EPERM", "EROFS", "ENOTSUP", "ENOSYS", "EINVAL", "EXDEV"]);
const NO_HARDLINK = new Set(["EINVAL", "EXDEV", "ENOTSUP", "ENOSYS", "EPERM"]);

const HolderSchema = z.object({
  pid: z.number().int().positive(),
  token: z.string().min(1),
  startedAt: z.string(),
  socket: z.string().min(1).optional(),
  secret: z.string().min(1).optional(),
  protocolVersion: z.number().int().positive().optional(),
});

export type LockHolder = z.infer<typeof HolderSchema>;

export interface LockEndpoint {
  socket: string;
  secret: string;
  protocolVersion: number;
}

export interface ProjectLock {
  /** The lock file, or null when the project folder could not take one. */
  readonly path: string | null;
  /** Publishes the local IPC broker endpoint into the lock file while this core still holds it. */
  publishEndpoint(endpoint: LockEndpoint): Promise<void>;
  /** Removes the lock while this core still holds it. Synchronous, so it also runs on `exit`. */
  release(): void;
}

function codeOf(error: unknown): string {
  return isObject(error) && typeof error.code === "string" ? error.code : "";
}

/** A lock file that does not parse is not a live core's lock: every lock is written whole. */
function parseHolder(text: string): LockHolder | null {
  try {
    const parsed = HolderSchema.safeParse(JSON.parse(text));
    return parsed.success ? parsed.data : null;
  } catch {
    return null;
  }
}

/** Signal 0 only asks whether the process exists; EPERM means it does, under another user. */
function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return codeOf(error) === "EPERM";
  }
}

/**
 * A lock with this process's pid and another token is left by an earlier core that had the
 * same pid, as a container restart gives; any other holder counts while its process lives.
 */
function holds(holder: LockHolder | null): holder is LockHolder {
  return holder !== null && holder.pid !== process.pid && alive(holder.pid);
}

/** Reads the current live lock holder for a project, or null when unlocked or stale. */
export async function readProjectLock(root: string): Promise<LockHolder | null> {
  const { lock: path } = projectPaths(root);
  const text = await readFile(path, "utf8").catch(() => null);
  if (text === null) return null;
  const holder = parseHolder(text);
  return holds(holder) ? holder : null;
}

/** Publishes a whole lock file in one step; falls back to exclusive create on FAT32/exFAT/SMB. */
async function create(path: string, self: LockHolder): Promise<boolean> {
  const payload = JSON.stringify(self);
  const temp = `${path}.${self.token}.tmp`;
  await writeFile(temp, payload, { mode: 0o600 });
  try {
    await link(temp, path);
    return true;
  } catch (error) {
    const code = codeOf(error);
    if (code === "EEXIST") return false;
    if (process.platform === "win32" && NO_HARDLINK.has(code)) {
      try {
        await writeFile(path, payload, { mode: 0o600, flag: "wx" });
        return true;
      } catch (fallbackError) {
        if (codeOf(fallbackError) === "EEXIST") return false;
        throw fallbackError;
      }
    }
    throw error;
  } finally {
    await rm(temp, { force: true });
  }
}

/**
 * Moves a dead core's lock aside and checks it is the lock that was judged dead: a lock
 * another core published in between goes back under its name.
 */
async function takeOver(path: string, stale: LockHolder | null): Promise<void> {
  const aside = `${path}.${randomUUID()}.stale`;
  try {
    await renameWithRetry(path, aside);
  } catch (error) {
    if (codeOf(error) === "ENOENT") return;
    throw error;
  }
  const moved = parseHolder(await readFile(aside, "utf8").catch(() => ""));
  if (moved !== null && moved.token !== stale?.token) {
    await link(aside, path)
      .catch(() => writeFile(path, JSON.stringify(moved), { mode: 0o600, flag: "wx" }))
      .catch(() => undefined);
  }
  await rm(aside, { force: true });
}

function held(path: string, self: LockHolder): ProjectLock {
  let released = false;
  return {
    path,
    async publishEndpoint(endpoint: LockEndpoint): Promise<void> {
      if (released) return;
      const current = parseHolder(await readFile(path, "utf8").catch(() => ""));
      if (current?.token !== self.token) return;
      const next: LockHolder = {
        ...self,
        socket: endpoint.socket,
        secret: endpoint.secret,
        protocolVersion: endpoint.protocolVersion,
      };
      const temp = `${path}.${self.token}.ep.tmp`;
      try {
        await writeFile(temp, JSON.stringify(next), { mode: 0o600 });
        await renameWithRetry(temp, path);
      } finally {
        await rm(temp, { force: true });
      }
    },
    release() {
      if (released) return;
      released = true;
      try {
        if (parseHolder(readFileSync(path, "utf8"))?.token === self.token) {
          rmSync(path, { force: true });
        }
      } catch {
        // The lock is already gone: nothing of this core is left to remove.
      }
    },
  };
}

/**
 * Makes this core the only one that writes the project's sessions, queue and checkpoints.
 * A live holder gets `waitMs` to let go (a reopened project restarts its core), a dead one
 * loses the lock at once. A read-only project runs unlocked.
 */
export async function lockProject(root: string, waitMs = LOCK_WAIT_MS): Promise<ProjectLock> {
  migrateDataDirectory(root);
  const { flecten, lock: path } = projectPaths(root);
  const self: LockHolder = {
    pid: process.pid,
    token: randomUUID(),
    startedAt: new Date().toISOString(),
  };
  const deadline = Date.now() + waitMs;
  try {
    await mkdir(flecten, { recursive: true });
    for (;;) {
      if (await create(path, self)) return held(path, self);
      const text = await readFile(path, "utf8").catch(() => null);
      if (text === null) continue;
      const holder = parseHolder(text);
      if (!holds(holder)) {
        // ponytail: a core that starts during another core's takeover may share the lock; one app instance makes that moot.
        await takeOver(path, holder);
        continue;
      }
      if (Date.now() >= deadline) throw new ProjectLockedError(holder.pid, path);
      await sleep(POLL_MS);
    }
  } catch (error) {
    if (UNLOCKABLE.has(codeOf(error))) {
      return { path: null, publishEndpoint: async () => undefined, release: () => undefined };
    }
    throw error;
  }
}
