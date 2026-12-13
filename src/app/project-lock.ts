import { randomUUID } from "node:crypto";
import { readFileSync, rmSync } from "node:fs";
import { link, mkdir, open, readFile, rm, stat, writeFile } from "node:fs/promises";
import { createConnection } from "node:net";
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
const TAKEOVER_STALE_MS = 5_000;
const ENDPOINT_PROBE_MS = 300;

/** The project folder takes no lock file: the core runs unlocked rather than not at all. */
const UNLOCKABLE = new Set(["EACCES", "EPERM", "EROFS", "ENOTSUP", "ENOSYS", "EINVAL", "EXDEV"]);
const NO_HARDLINK = new Set(["EINVAL", "EXDEV", "ENOTSUP", "ENOSYS", "EPERM"]);

const HolderSchema = z.object({
  pid: z.number().int().positive(),
  token: z.string().min(1),
  startedAt: z.string(),
  startTime: z.string().min(1).optional(),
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

export interface LinuxProcStat {
  state: string;
  startTime: string;
}

/** Parses `/proc/<pid>/stat` fields 3 (state) and 22 (starttime) while tolerating spaces/parens in comm. */
export function parseLinuxProcStat(raw: string): LinuxProcStat | null {
  const closeParen = raw.lastIndexOf(")");
  if (closeParen < 0) return null;
  const fields = raw
    .slice(closeParen + 2)
    .trim()
    .split(" ")
    .filter(Boolean);
  const state = fields[0];
  const startTime = fields[19];
  if (!state || !startTime) return null;
  return { state, startTime };
}

function readLinuxProcStat(pid: number): LinuxProcStat | null {
  if (process.platform !== "linux") return null;
  try {
    return parseLinuxProcStat(readFileSync(`/proc/${pid}/stat`, "utf8"));
  } catch {
    return null;
  }
}

function probeSocket(address: string, timeoutMs = ENDPOINT_PROBE_MS): Promise<boolean> {
  return new Promise<boolean>((resolve) => {
    const socket = createConnection(address);
    let settled = false;
    const done = (live: boolean): void => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      socket.destroy();
      resolve(live);
    };
    const timer = setTimeout(() => done(false), timeoutMs);
    socket.once("connect", () => done(true));
    socket.once("error", () => done(false));
  });
}

/** Signal 0 asks whether the process exists; Linux also detects zombies and PID reuse via /proc. */
function checkPid(pid: number, expectedStartTime?: string): "alive" | "dead" | "eperm" {
  let eperm = false;
  try {
    process.kill(pid, 0);
  } catch (error) {
    if (codeOf(error) === "EPERM") eperm = true;
    else return "dead";
  }
  const proc = readLinuxProcStat(pid);
  if (proc !== null) {
    if (proc.state === "Z" || proc.state === "X") return "dead";
    if (expectedStartTime !== undefined && proc.startTime !== expectedStartTime) return "dead";
  }
  return eperm ? "eperm" : "alive";
}

/**
 * A lock with this process's pid and another token is left by an earlier core that had the
 * same pid, as a container restart gives; any other holder counts while its process lives.
 */
async function holds(holder: LockHolder | null): Promise<boolean> {
  if (holder === null || holder.pid === process.pid) return false;
  const status = checkPid(holder.pid, holder.startTime);
  if (status === "alive") return true;
  if (status === "dead") return false;
  // Another user now owns this PID: verify broker endpoint liveness if published so PID reuse cannot deadlock.
  if (holder.socket) return probeSocket(holder.socket);
  return true;
}

/** Reads the current live lock holder for a project, or null when unlocked or stale. */
export async function readProjectLock(root: string): Promise<LockHolder | null> {
  const { lock: path } = projectPaths(root);
  const text = await readFile(path, "utf8").catch(() => null);
  if (text === null) return null;
  const holder = parseHolder(text);
  return (await holds(holder)) ? holder : null;
}

/** Publishes a whole lock file in one step; falls back to exclusive create when link() is unsupported. */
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
    if (NO_HARDLINK.has(code)) {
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

function sameHolder(left: LockHolder | null, right: LockHolder | null): boolean {
  if (left === null && right === null) return true;
  if (left === null || right === null) return false;
  return left.token === right.token && left.pid === right.pid;
}

/**
 * Coordinates dead-lock cleanup with an exclusive takeover guard so two simultaneous starters
 * cannot race and clobber the winner's freshly published live lock.
 */
async function takeOver(path: string, stale: LockHolder | null): Promise<void> {
  const guardPath = `${path}.takeover`;
  let guardOwned = false;
  try {
    const handle = await open(guardPath, "wx", 0o600);
    await handle.close();
    guardOwned = true;
  } catch (error) {
    if (codeOf(error) === "EEXIST") {
      const info = await stat(guardPath).catch(() => null);
      if (info && Date.now() - info.mtimeMs >= TAKEOVER_STALE_MS) {
        await rm(guardPath, { force: true });
      }
      return;
    }
    if (!NO_HARDLINK.has(codeOf(error))) throw error;
  }

  try {
    const currentText = await readFile(path, "utf8").catch(() => null);
    if (currentText === null) return;
    const current = parseHolder(currentText);
    if (!sameHolder(current, stale) && (await holds(current))) return;

    const aside = `${path}.${randomUUID()}.stale`;
    try {
      await renameWithRetry(path, aside);
    } catch (error) {
      if (codeOf(error) === "ENOENT") return;
      throw error;
    }
    const moved = parseHolder(await readFile(aside, "utf8").catch(() => ""));
    if (moved !== null && !sameHolder(moved, stale) && (await holds(moved))) {
      await link(aside, path)
        .catch(() => writeFile(path, JSON.stringify(moved), { mode: 0o600, flag: "wx" }))
        .catch(() => undefined);
    }
    await rm(aside, { force: true });
  } finally {
    if (guardOwned) await rm(guardPath, { force: true });
  }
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
  return lockFile(flecten, path, waitMs);
}

/**
 * Takes the exclusive pid lock file `path` inside `directory`. The project lock and the
 * single flectend daemon of a profile are the same kind of lock: atomic to take, released on
 * exit, and reclaimed from a dead holder.
 */
export async function lockFile(
  directory: string,
  path: string,
  waitMs: number,
): Promise<ProjectLock> {
  const startTime = readLinuxProcStat(process.pid)?.startTime;
  const self: LockHolder = {
    pid: process.pid,
    token: randomUUID(),
    startedAt: new Date().toISOString(),
    ...(startTime ? { startTime } : {}),
  };
  const deadline = Date.now() + waitMs;
  try {
    await mkdir(directory, { recursive: true });
    for (;;) {
      if (await create(path, self)) return held(path, self);
      const text = await readFile(path, "utf8").catch(() => null);
      if (text === null) continue;
      const holder = parseHolder(text);
      if (holder === null || !(await holds(holder))) {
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
