import { randomBytes } from "node:crypto";
import { readFileSync, rmSync } from "node:fs";
import { mkdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import packageJson from "../../package.json";
import {
  DAEMON_HOST,
  DAEMON_LOCK_FILE,
  DAEMON_NAME,
  DAEMON_PROTOCOL_VERSION,
  type DaemonRecord,
  daemonRecordPath,
  parseDaemonRecord,
} from "../../shared/daemon-protocol.cjs";
import { lockFile, type ProjectLock } from "../app/project-lock";
import { ProjectLockedError } from "../errors";
import { atomicWrite } from "../util/atomic";
import { registerRedactionSecret } from "../util/redact";
import { createRequestGuard, createToken, type RequestGuard } from "./auth";
import { MAX_COMMAND_BYTES } from "./command-check";
import { DEFAULT_RING_LIMITS, type RingLimits } from "./event-ring";
import { createFetchHandler } from "./http";
import { DaemonError, problemOf } from "./problem";
import { createRuntimeSpawner, runtimeCommand } from "./runtime-process";
import type { DaemonHello, OpenWorkspace, Retention } from "./schema";
import { type SocketData, socketHandlers } from "./socket";
import { WorkspaceRegistry } from "./workspaces";

const COMMAND_TIMEOUT_MS = 120_000;
/** Lets the answer to `POST /v1/shutdown` leave before connections close. */
const SHUTDOWN_DELAY_MS = 20;

export interface DaemonOptions {
  /** Directory of the settings profile the daemon serves; one daemon per profile. */
  profile: string;
  /** Loopback port; 0 or absent picks a free one. */
  port?: number;
  /** Lives only as long as the process that started it. */
  owned?: boolean;
  retain?: Retention;
  /** A workspace to start right away, before the first client asks. */
  open?: { cwd: string; projectless: boolean };
  /** Only a host with a launcher can replace itself. No client chooses the command or profile. */
  onRestart?(workspaces: OpenWorkspace[]): void;
  /** Command that starts a workspace runtime; defaults to this agent. */
  runtime?: readonly string[];
  env?: Readonly<Record<string, string | undefined>>;
  log?(line: string): void;
  graceMs?: number;
  commandTimeoutMs?: number;
  heartbeatMs?: number;
  ring?: RingLimits;
  /** Waits between automatic restarts of an `always` runtime that exits on its own. */
  restartDelaysMs?: readonly number[];
}

export interface Daemon {
  readonly record: DaemonRecord;
  readonly registry: WorkspaceRegistry;
  /** Stops runtimes, closes connections and removes the discovery record. Idempotent. */
  stop(): Promise<void>;
  /** Resolves once the daemon has stopped, whoever asked for it. */
  readonly stopped: Promise<void>;
  /** Removes the record and the lock at once, for a process that is already exiting. */
  releaseSync(): void;
}

/** Another live daemon already serves the profile. */
export class DaemonRunningError extends Error {
  readonly pid: number;

  constructor(pid: number) {
    super(`flectend already serves this profile (pid ${pid})`);
    this.name = "DaemonRunningError";
    this.pid = pid;
  }
}

/** Profiles this process serves: the pid lock cannot tell two daemons of one process apart. */
const serving = new Set<string>();

function removeRecord(profile: string, token: string): void {
  const path = daemonRecordPath(profile);
  try {
    if (parseDaemonRecord(readFileSync(path, "utf8"))?.token === token) rmSync(path);
  } catch {
    // The record is already gone or belongs to a newer daemon.
  }
}

/**
 * Starts the headless core of a profile: takes the single-instance lock, listens on
 * loopback, and publishes where it listens in a private discovery record. Clients are the
 * desktop app, the `host` CLI and anything else that reads the record.
 */
export async function startDaemon(options: DaemonOptions): Promise<Daemon> {
  const profile = resolve(options.profile);
  if (serving.has(profile)) throw new DaemonRunningError(process.pid);
  serving.add(profile);
  let lock: ProjectLock;
  try {
    await mkdir(profile, { recursive: true, mode: 0o700 });
    lock = await lockFile(profile, join(profile, DAEMON_LOCK_FILE), 0);
  } catch (error) {
    serving.delete(profile);
    throw error instanceof ProjectLockedError ? new DaemonRunningError(error.pid) : error;
  }
  const token = createToken();
  const forgetToken = registerRedactionSecret(token);
  const epoch = randomBytes(8).toString("hex");
  const startedAt = new Date().toISOString();
  const owned = options.owned === true;
  const retain: Retention = options.retain ?? (owned ? "clients" : "always");
  const ring = options.ring ?? DEFAULT_RING_LIMITS;
  const log = options.log ?? (() => undefined);
  const registry = new WorkspaceRegistry({
    epoch,
    retain,
    log,
    ring,
    spawn: createRuntimeSpawner({
      command: options.runtime ?? runtimeCommand(),
      profile,
      env: options.env ?? process.env,
    }),
    ...(options.graceMs === undefined ? {} : { graceMs: options.graceMs }),
    ...(options.restartDelaysMs === undefined ? {} : { restartDelaysMs: options.restartDelaysMs }),
  });

  let released = false;
  const releaseSync = (): void => {
    if (released) return;
    released = true;
    removeRecord(profile, token);
    lock.release();
    serving.delete(profile);
    forgetToken();
  };

  let server: Bun.Server<SocketData> | undefined;
  let innerGuard: RequestGuard | undefined;
  let stopping: Promise<void> | undefined;
  let restarting = false;
  let finish = (): void => undefined;
  const stopped = new Promise<void>((done) => {
    finish = done;
  });
  const stop = (): Promise<void> => {
    stopping ??= (async () => {
      try {
        await registry.closeAll(restarting);
        await server?.stop(true);
      } finally {
        releaseSync();
        finish();
      }
    })();
    return stopping;
  };
  let shutdownRequested = false;
  const shutdown = (): void => {
    shutdownRequested = true;
    setTimeout(() => void stop(), SHUTDOWN_DELAY_MS);
  };
  const restart = async (): Promise<void> => {
    if (stopping || shutdownRequested)
      throw new DaemonError(503, "shutting_down", "daemon is stopping");
    const workspaces = await registry.prepareRestart();
    if (stopping || shutdownRequested)
      throw new DaemonError(503, "shutting_down", "daemon is stopping");
    options.onRestart?.(workspaces);
    restarting = true;
    shutdown();
  };
  const hello = (): DaemonHello => ({
    name: DAEMON_NAME,
    version: packageJson.version,
    protocolVersion: DAEMON_PROTOCOL_VERSION,
    epoch,
    pid: process.pid,
    startedAt,
    owned,
    retain,
    capabilities: {
      transports: ["http", "sse", "websocket"],
      resume: true,
      ...(options.onRestart ? { restart: true } : {}),
    },
    limits: {
      maxCommandBytes: MAX_COMMAND_BYTES,
      replayEntries: ring.maxEntries,
      replayChars: ring.maxChars,
    },
  });

  try {
    const listening = Bun.serve<SocketData>({
      hostname: DAEMON_HOST,
      port: options.port ?? 0,
      idleTimeout: 30,
      maxRequestBodySize: MAX_COMMAND_BYTES,
      fetch: createFetchHandler({
        guard: {
          check: (request) => {
            innerGuard ??= createRequestGuard(token, listening.port ?? 0);
            return innerGuard.check(request);
          },
        },
        registry,
        epoch,
        hello,
        stopping: () => stopping !== undefined || shutdownRequested,
        shutdown,
        ...(options.onRestart ? { restart } : {}),
        commandTimeoutMs: options.commandTimeoutMs ?? COMMAND_TIMEOUT_MS,
        ...(options.heartbeatMs === undefined ? {} : { heartbeatMs: options.heartbeatMs }),
      }),
      websocket: socketHandlers(),
      error: (error) => problemOf(error),
    });
    server = listening;
    const record: DaemonRecord = {
      name: DAEMON_NAME,
      pid: process.pid,
      url: `http://${DAEMON_HOST}:${listening.port}`,
      token,
      protocolVersion: DAEMON_PROTOCOL_VERSION,
      version: packageJson.version,
      epoch,
      startedAt,
      owned,
    };
    await atomicWrite(daemonRecordPath(profile), `${JSON.stringify(record)}\n`, 0o600);
    if (options.open !== undefined) {
      try {
        registry.open(options.open);
      } catch (error) {
        log(
          `could not open ${options.open.cwd}: ${error instanceof Error ? error.message : error}`,
        );
      }
    }
    return { record, registry, stop, stopped, releaseSync };
  } catch (error) {
    await server?.stop(true);
    releaseSync();
    throw error;
  }
}
