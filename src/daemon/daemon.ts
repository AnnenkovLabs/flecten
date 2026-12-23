import { randomBytes } from "node:crypto";
import { existsSync, readFileSync, rmSync } from "node:fs";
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
import { REMOTE_DEFAULT_PORT, REMOTE_UPLOAD_MAX_BYTES } from "../../shared/remote";
import { lockFile, type ProjectLock } from "../app/project-lock";
import { Computers } from "../computers/computers";
import type { Network } from "../computers/connection";
import { profileModels } from "../computers/models";
import { Presence } from "../computers/presence";
import { localProjects, peerProjects } from "../computers/projects";
import { loadSecrets } from "../config/secrets";
import { ProjectLockedError } from "../errors";
import { HOOK } from "../lines/github/crypto";
import { ServerHost, serverName } from "../server/host";
import { LinkClient } from "../server/link-client";
import { migrateLines } from "../server/migrate";
import { serverRoutes } from "../server/routes";
import { atomicWrite } from "../util/atomic";
import { registerRedactionSecret } from "../util/redact";
import { createRequestGuard, createToken, type RequestGuard } from "./auth";
import { MAX_COMMAND_BYTES } from "./command-check";
import { DEFAULT_RING_LIMITS, type RingLimits } from "./event-ring";
import { Flamewake } from "./flamewake/engine";
import { createFetchHandler } from "./http";
import { LinesObserver, linesHome } from "./lines";
import { DaemonError, problemOf } from "./problem";
import { RemoteControl } from "./remote/control";
import { createRuntimeSpawner, runtimeCommand } from "./runtime-process";
import type { DaemonHello, OpenWorkspace, Retention } from "./schema";
import { type SocketData, socketHandlers } from "./socket";
import { linkChanged } from "./wire";
import { WorkspaceRegistry, workspaceId } from "./workspaces";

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
  service?: boolean;
  /** Run as a Flecten server: remote listener always on, computers link in, retention `always`. */
  server?: boolean;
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
  /** How the daemon sees the network around it; tests replace parts of it. */
  network?: Network & { addresses?(): string[] };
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
  const home = linesHome(profile, (options.env ?? process.env).FLECTEN_CONFIG || undefined);
  const lines = new LinesObserver();
  if (serving.has(profile)) throw new DaemonRunningError(process.pid);
  serving.add(profile);
  let lock: ProjectLock;
  try {
    await mkdir(profile, { recursive: true, mode: 0o700 });
    lock = await lockFile(profile, join(profile, DAEMON_LOCK_FILE), options.service ? 30000 : 0);
  } catch (error) {
    serving.delete(profile);
    throw error instanceof ProjectLockedError ? new DaemonRunningError(error.pid) : error;
  }
  const token = createToken();
  const forgetToken = registerRedactionSecret(token);
  const epoch = randomBytes(8).toString("hex");
  const startedAt = new Date().toISOString();
  const owned = options.owned === true;
  const serverMode = options.server === true;
  const retain: Retention = serverMode
    ? "always"
    : (options.retain ?? (owned ? "clients" : "always"));
  const ring = options.ring ?? DEFAULT_RING_LIMITS;
  const log = options.log ?? (() => undefined);
  let remote: RemoteControl | undefined;
  let link: LinkClient | undefined;
  let computers: Computers | undefined;
  const registry: WorkspaceRegistry = new WorkspaceRegistry({
    daemon: (command, id, stream, workspace) => {
      // No event tells of a deleted chat; the list is read half a second later, once it is gone.
      if (command.type === "sessions.delete") presence.refresh();
      return flamewake.command(command, id, stream) ?? computers?.command(command, id, workspace);
    },
    computers: {
      spawn: (location) => {
        if (!computers) throw new Error("A server connects to no computers.");
        return computers.spawn(location);
      },
    },
    epoch,
    retain,
    log,
    ring,
    ...(home ? { home } : {}),
    // The server's folders are the server's to observe, not this computer's.
    server: {
      spawn: (cwd, _projectless, handlers) => {
        if (!link) throw new Error("This computer is not linked to a server.");
        return link.runtime(cwd, handlers);
      },
      home: () => link?.home,
    },
    observe: (workspace, message) => {
      // Events of another computer are observed there.
      if (workspace.location && workspace.location !== "server") return;
      flamewake.pass.observe(workspace, message);
      if (workspace.location) return;
      computers?.observe(message);
      presence.observe(workspace, message);
      remote?.notifications.observe(workspace, message);
      lines.observe(workspace, message);
      link?.observe(workspace, message);
    },
    spawn: createRuntimeSpawner({
      ...(home ? { home } : {}),
      command: options.runtime ?? runtimeCommand(),
      profile,
      env: options.env ?? process.env,
    }),
    ...(options.graceMs === undefined ? {} : { graceMs: options.graceMs }),
    ...(options.restartDelaysMs === undefined ? {} : { restartDelaysMs: options.restartDelaysMs }),
  });

  const flamewake = new Flamewake(profile, options, registry, lines);
  const presence = new Presence({
    registry,
    projects: peerProjects(profile, serverMode),
    hello: () => ({ version: packageJson.version, epoch }),
    addresses: options.network?.addresses ?? (() => remote?.addresses() ?? []),
    models: profileModels(profile, options.env ?? process.env),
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
        await flamewake.stop();
        lines.stop();
        link?.stop();
        presence.stop();
        computers?.halt();
        await Promise.all([registry.closeAll(restarting), remote?.stop()]);
        await computers?.stop();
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
      remote: true,
      ...(options.onRestart ? { restart: true } : {}),
    },
    limits: {
      maxCommandBytes: MAX_COMMAND_BYTES,
      replayEntries: ring.maxEntries,
      replayChars: ring.maxChars,
    },
  });

  try {
    const gateway = {
      registry,
      epoch,
      hello,
      stopping: () => stopping !== undefined || shutdownRequested,
      commandTimeoutMs: options.commandTimeoutMs ?? COMMAND_TIMEOUT_MS,
      ...(options.heartbeatMs === undefined ? {} : { heartbeatMs: options.heartbeatMs }),
    };
    const env = options.env ?? process.env;
    const openHome = async () => {
      if (!home) return;
      await mkdir(home, { recursive: true, mode: 0o700 });
      lines.sink = undefined;
      lines.start(registry.open({ cwd: home }));
    };
    const closeHome = async () => {
      lines.stop();
      const open = home && registry.get(workspaceId(home));
      if (open) await registry.close(open.id, true);
    };
    /** Lines of a linked computer run on the server: pause and close the local ones. */
    const closeLocalLines = async () => {
      const open = home && registry.get(workspaceId(home));
      if (open)
        await open
          .request({ type: "lines.pause" }, 20_000)
          .catch((error) => log(`could not pause local lines: ${String(error)}`));
      await closeHome();
    };
    /** The desktop's Lines is the server's home, reached through the link. */
    const openLinkHome = () => {
      const serverHome = link?.home;
      if (!link || !serverHome) return;
      lines.stop();
      lines.sink = (event) => {
        if (event.kind === "activity" && event.device === "desktop") link?.activity();
      };
      lines.start(registry.open({ cwd: serverHome, location: "server" }));
    };
    const linkOnline = async () => {
      await closeLocalLines();
      openLinkHome();
      for (const workspace of registry.remote()) workspace.open();
    };
    const host = serverMode
      ? new ServerHost({
          profile,
          version: packageJson.version,
          url: env.FLECTEN_SERVER_URL || `http://${DAEMON_HOST}:${REMOTE_DEFAULT_PORT}`,
          name: serverName(profile, env),
          registry,
          hub: () => remote?.hub,
          home: () => home,
          stopLines: closeHome,
          startLines: openHome,
          commandTimeoutMs: gateway.commandTimeoutMs,
        })
      : undefined;
    const control = new RemoteControl({
      ...gateway,
      profile,
      presence,
      ...(serverMode
        ? {
            github: {
              secret: async () => (await loadSecrets(profile, [HOOK]))[HOOK] ?? "",
              deliver: (delivery: { id: string; event: string; body: string }) =>
                lines.send({ kind: "github.delivery", ...delivery }),
            },
          }
        : {}),
      computers: () => computers,
      uiDir: options.env?.FLECTEN_UI_DIR,
      activity: (device) => lines.send({ kind: "activity", device }),
      handoff(enabled) {
        restarting = enabled;
        shutdown();
      },
      ...(host
        ? {
            server: {
              home: () => home,
              observe: (workspace, message) => lines.observe(workspace, message),
              activity: () => lines.send({ kind: "activity", device: "desktop" }),
              online: (computerId, online) => lines.send({ kind: "link", computerId, online }),
              execute: (command) => host.run(command),
            },
          }
        : {}),
    });
    remote = control;
    if (!serverMode) {
      link = new LinkClient({
        profile,
        version: packageJson.version,
        registry,
        commandTimeoutMs: gateway.commandTimeoutMs,
        changed: (state) => registry.announce(linkChanged(state)),
        online: () => void linkOnline().catch((error) => log(`link: ${String(error)}`)),
      });
      computers = new Computers({
        profile,
        version: packageJson.version,
        epoch,
        env,
        registry: () => registry,
        announce: (message) => registry.announce(message),
        observe: () => control.computersChanged(),
        projects: localProjects(profile, link, !!home),
        refresh: () => presence.refresh(),
        running: () => presence.running(),
        network: options.network,
        log,
      });
    }
    const listening = Bun.serve<SocketData>({
      hostname: DAEMON_HOST,
      port: options.port ?? 0,
      idleTimeout: 30,
      // Uploads for another computer pass through; JSON bodies keep their own limit.
      maxRequestBodySize: REMOTE_UPLOAD_MAX_BYTES + 1,
      fetch: createFetchHandler({
        guard: {
          check: (request) => {
            innerGuard ??= createRequestGuard(token, listening.port ?? 0);
            return innerGuard.check(request);
          },
        },
        ...gateway,
        ...(computers ? { computers } : {}),
        flamewake: (request, parts) => flamewake.tasks.route(flamewake, request, parts),
        remote: (request, server, parts) => control.handle(request, server, parts),
        server: serverRoutes({
          ...(host ? { server: { host, hub: () => control.hub } } : {}),
          ...(link
            ? {
                link: {
                  client: link,
                  migrate: async () => {
                    await closeLocalLines();
                    await migrateLines(
                      profile,
                      (command) => link?.forward(command) ?? Promise.resolve(),
                    );
                  },
                  connect: async (url: string, code: string) => link?.connect(url, code),
                  disconnect: async () => {
                    await link?.disconnect();
                    for (const workspace of registry.remote())
                      await registry.close(workspace.id, true);
                    lines.stop();
                    await openHome();
                    await registry
                      .get(workspaceId(home ?? ""))
                      ?.request({ type: "lines.resume" }, 20_000)
                      .catch(() => undefined);
                  },
                },
              }
            : {}),
        }),
        shutdown,
        ...(options.onRestart ? { restart } : {}),
      }),
      websocket: socketHandlers(lines),
      error: (error) => problemOf(error),
    });
    server = listening;
    await control.start();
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
    await flamewake.start();
    computers?.start();
    if (options.open !== undefined) {
      try {
        registry.open(options.open);
      } catch (error) {
        log(
          `could not open ${options.open.cwd}: ${error instanceof Error ? error.message : error}`,
        );
      }
    }
    if (link?.linked) {
      link.start();
      openLinkHome();
    } else if (serverMode || (home && existsSync(join(home, "lines.json")))) await openHome();
    else {
      // Nobody has used Lines on this profile: the home opens with the first Lines command.
      let waking: Promise<unknown> | undefined;
      lines.wake = async () => {
        if (!home || link?.linked) return undefined;
        waking ??= openHome();
        await waking;
        return lines.home;
      };
    }
    return { record, registry, stop, stopped, releaseSync };
  } catch (error) {
    await flamewake.stop();
    presence.stop();
    await computers?.stop();
    await remote?.stop();
    await server?.stop(true);
    releaseSync();
    throw error;
  }
}
