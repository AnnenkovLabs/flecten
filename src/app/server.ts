import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { AtlasChangedSchema } from "../../shared/atlas";
import { ChatGptChangedSchema } from "../../shared/chatgpt";
import { productEnv } from "../../shared/environment.cjs";
import { GitEventSchema } from "../../shared/git";
import { AtlasError } from "../atlas/files";
import { startupRepoMap } from "../core/repo-map";
import { runHostCli } from "../daemon/cli";
import { ProjectLockedError } from "../errors";
import { runModuleHost } from "../modules/host";
import { LIST_CHANGES, refusalCode } from "../move/error";
import { DiagnosticsRuntime } from "../observability/runtime";
import { TelemetryRuntime } from "../observability/telemetry";
import { isObject } from "../util/json";
import { redact } from "../util/redact";
import { attachPeers } from "./agent/peers/service";
import { relayBrowser } from "./browser-handlers";
import type { ProjectLock } from "./project-lock";
import { scheduleRuntime } from "./schedule/wire";
import { type CommandInput, createHandlers, isCommandType, REFRESH_AFTER } from "./server-handlers";
import { createAppService } from "./service";
import {
  acquireOrAttach,
  createAttachedForwarder,
  createBoundedLineReader,
} from "./sidecar-attach";
import {
  type BrokerClient,
  MAX_IPC_LINE_BYTES,
  type SidecarBroker,
  startSidecarBroker,
} from "./sidecar-broker";
import { STORAGE_COMMANDS, StorageBootstrap } from "./storage-bootstrap";
import { runVoiceHost } from "./voice/host";

const SHUTDOWN_WATCHDOG_MS = 5_000;

interface ReplySink {
  send(message: unknown): void;
}

const LOCAL_REFRESH_ONLY: ReadonlySet<string> = new Set(["hello", "status"]);

function writeLocal(message: unknown): void {
  const safe =
    isObject(message) && message.type === "error" && typeof message.message === "string"
      ? { ...message, message: redact(message.message) }
      : message;
  process.stdout.write(`${JSON.stringify(safe)}\n`);
}

function requestIdOf(command: Record<string, unknown>): string | undefined {
  return typeof command.requestId === "string" ? command.requestId : undefined;
}

function respond(sink: ReplySink, requestId: string | undefined, data: unknown): void {
  if (!requestId) {
    sink.send(data);
    return;
  }
  sink.send({
    type: "response",
    requestId,
    ...(isObject(data) ? data : { data }),
  });
}

function respondError(sink: ReplySink, requestId: string | undefined, message: string): void {
  sink.send({
    type: "response",
    ...(requestId ? { requestId } : {}),
    ok: false,
    error: redact(message),
  });
}

function fail(sink: ReplySink, requestId: string | undefined) {
  return (error: unknown): void => {
    const message = error instanceof Error ? error.message : String(error);
    if (error instanceof AtlasError) {
      const { code, revision } = error;
      if (requestId) respond(sink, requestId, { ok: false, error: code, code, revision });
      else sink.send({ type: "error", code, message });
      return;
    }
    const code = refusalCode(error);
    if (code && requestId) {
      respond(sink, requestId, { ok: false, error: redact(message), code });
      return;
    }
    if (requestId) respondError(sink, requestId, message);
    else sink.send({ type: "error", code: "invalid_input", message });
  };
}

function parseCommand(line: string, sink: ReplySink): CommandInput | null {
  let command: unknown;
  try {
    command = JSON.parse(line);
  } catch {
    sink.send({ type: "error", code: "invalid_input", message: "command is not valid JSON" });
    return null;
  }
  if (!isObject(command) || typeof command.type !== "string" || !isCommandType(command.type)) {
    sink.send({ type: "error", code: "invalid_input", message: "command needs a valid type" });
    return null;
  }
  return command as CommandInput;
}

async function main(): Promise<void> {
  const bootStartedAt = performance.now();
  const cwd = productEnv("CWD")?.trim() || process.cwd();
  const localSink: ReplySink = { send: writeLocal };
  const migration = new StorageBootstrap(cwd, writeLocal);
  const initialized = migration.initialize();
  let releaseRuntime!: () => void;
  const runtimeReady = new Promise<void>((resolve) => {
    releaseRuntime = resolve;
  });

  let dispatch = async (input: CommandInput, sink: ReplySink): Promise<void> => {
    await initialized;
    if (!migration.blocked) {
      await runtimeReady;
      return dispatch(input, sink);
    }
    respond(sink, requestIdOf(input), { ok: true, ...(await migration.command(input.type)) });
  };

  let forwardAttached: ((line: string) => void) | null = null;
  let buffering = false;
  const bufferedLines: string[] = [];
  let stdinClosed = false;
  let stopping = false;

  const handleLocalLine = (line: string): void => {
    if (!line.trim()) return;
    if (forwardAttached) {
      forwardAttached(line);
      return;
    }
    if (buffering) {
      bufferedLines.push(line);
      return;
    }
    const command = parseCommand(line, localSink);
    if (!command) return;
    void dispatch(command, localSink).catch(fail(localSink, requestIdOf(command)));
  };

  const exitCode = (): number => (typeof process.exitCode === "number" ? process.exitCode : 0);
  let activeCleanup: () => void = () => process.exit(exitCode());
  const onStdinClose = (): void => {
    stdinClosed = true;
    stopping = true;
    activeCleanup();
  };
  const onSignal = (): void => {
    stopping = true;
    activeCleanup();
  };
  const stdinReader = createBoundedLineReader(process.stdin, {
    maxBytes: MAX_IPC_LINE_BYTES,
    onLine: handleLocalLine,
    onOversize: () =>
      localSink.send({ type: "error", code: "invalid_input", message: "command exceeds 4 MiB" }),
    onClose: onStdinClose,
  });
  process.once("SIGTERM", onSignal);
  process.once("SIGINT", onSignal);

  await initialized;
  const migrationNeeded = migration.blocked;
  const migrationStartedAt = performance.now();
  await migration.ready;
  const migrationDurationMs = performance.now() - migrationStartedAt;

  // One live core per project: secondary processes attach over a local socket and promote if primary exits.
  let lock!: ProjectLock;
  let broker: SidecarBroker | null = null;
  for (;;) {
    if (stopping || stdinClosed) process.exit(0);
    const acquired = await acquireOrAttach(cwd);
    if (acquired.mode === "primary") {
      lock = acquired.lock;
      activeCleanup = () => {
        lock.release();
        broker?.cleanupSync();
        process.exit(exitCode());
      };
      break;
    }
    const attached = acquired.broker;
    const forwarder = createAttachedForwarder(attached, {
      writeLine: (line) => process.stdout.write(`${line}\n`),
      onRequestError: (requestId, message) => {
        if (requestId) respondError(localSink, requestId, message);
        else localSink.send({ type: "error", code: "invalid_input", message });
      },
      maxBytes: MAX_IPC_LINE_BYTES,
    });
    activeCleanup = () => {
      forwarder.rejectPending("Sidecar shutting down before primary completed the request");
      attached.close();
      process.exit(exitCode());
    };
    buffering = false;
    forwardAttached = (line) => forwarder.send(line);
    for (const queued of bufferedLines.splice(0)) forwardAttached(queued);
    await attached.closed;
    forwarder.rejectPending("Primary sidecar disconnected before completing the request");
    forwardAttached = null;
    if (stopping || stdinClosed) process.exit(0);
    buffering = true;
    activeCleanup = () => process.exit(0);
  }

  process.once("exit", () => lock.release());
  const projectless = productEnv("PROJECTLESS") === "1";
  const broadcast = (message: unknown): void => {
    writeLocal(message);
    broker?.broadcast(message);
  };

  if (lock.path !== null) {
    broker = await startSidecarBroker({
      cwd,
      onAttach(client: BrokerClient) {
        void runtimeReady
          .then(async () => client.send(await status()))
          .catch(fail(client, undefined));
      },
      onLine(line: string, client: BrokerClient) {
        const command = parseCommand(line, client);
        if (!command) return;
        void dispatch(command, client).catch(fail(client, requestIdOf(command)));
      },
    });
    process.once("exit", () => broker?.cleanupSync());
    await lock.publishEndpoint(broker.endpoint);
  }

  const app = await createAppService(cwd, projectless ? null : cwd, () => {
    void ready().catch(fail(localSink, undefined));
  });
  let cachedConfig = app.settings().config;
  let cachedInfo = app.info();
  const refreshTelemetryCache = (): void => {
    cachedConfig = app.settings().config;
    cachedInfo = app.info();
  };
  const diagnostics = new DiagnosticsRuntime(cwd);
  diagnostics.monitorRejections();
  const telemetry = new TelemetryRuntime({
    cwd,
    getConfig: () => cachedConfig,
    getInfo: () => cachedInfo,
  });
  await telemetry.init();
  if (migrationNeeded) telemetry.recordMigration({ ok: true, durationMs: migrationDurationMs });
  app.session.subscribe((event) => {
    diagnostics.record(event);
    telemetry.recordEvent(event);
  });
  process.on("uncaughtExceptionMonitor", (error) => {
    void diagnostics.crash(error);
    void telemetry.recordCrash(error);
  });

  const status = async (): Promise<Record<string, unknown>> => {
    refreshTelemetryCache();
    const session = (await app.session.send({
      type: "status",
      ...(app.lines ? { sessionId: app.lines.first.book.sessionId } : {}),
    })) as Record<string, unknown>;
    const { sessionId: _sessionId, ...runtime } = session;
    return {
      ...runtime,
      type: "status",
      ...cachedInfo,
      telemetry: telemetry.status(),
      sessions: app.session.activity(),
    };
  };

  const ready = async (): Promise<void> => broadcast(await status());
  const lines = app.lines;
  if (lines) {
    lines.emit = (state) => broadcast({ type: "lines.changed", state });
    lines.record = (event) => diagnostics.record(event);
    lines.push = (line, text) =>
      writeLocal({ type: "lines.push", lineId: line.id, name: line.name, text });
  }
  app.atlas.watch((space, paths) => {
    if (lines && space === "personal")
      for (const path of paths)
        for (const line of lines.lines) lines.background(line.memory.changed(path));
    broadcast(AtlasChangedSchema.parse({ type: "atlas.changed", space, paths }));
  });
  app.chatgpt.subscribe((state) =>
    broadcast(ChatGptChangedSchema.parse({ type: "chatgpt.changed", state })),
  );
  app.git?.subscribe((event) => broadcast(GitEventSchema.parse(event)));
  app.pulls?.subscribe((event) => broadcast(GitEventSchema.parse(event)));
  app.session.subscribeStamped((event) => {
    if (
      lines &&
      ["message.delta", "reasoning.delta", "message.started", "tool_call.progress"].includes(
        event.type,
      )
    )
      return;
    broadcast(event);
  });
  app.ideTerminal.subscribe((event) => broadcast({ type: "terminal.event", event }));
  relayBrowser(app.browser, app.agentHost, (event) => broadcast({ type: "browser.event", event }));
  const handlers = createHandlers(
    app,
    (message, context) => {
      telemetry.capture("run.error", { code: "run_failed", role: "single" });
      broadcast({ type: "error", code: "run_failed", message, ...context });
    },
    diagnostics,
    telemetry,
  );
  app.agentHost.attach({
    command: async (type, args) => {
      const reply = await handlers[type]({ ...args, type });
      // The interface learns about a change an agent made as it does about its own.
      if (REFRESH_AFTER.has(type)) await ready();
      return reply;
    },
    broadcast,
  });
  attachPeers(cwd, app);
  const schedules = lines ? undefined : scheduleRuntime(cwd, app, broadcast);
  let recovering = true;
  let inFlight = 0;
  dispatch = async (input, sink) => {
    const requestId = requestIdOf(input);
    if (input.type === "status" && input.forRestart === true) {
      // Fire-and-forget reads can still be resolving after the gateway has drained its requests.
      const deadline = performance.now() + 1_250;
      while ((recovering || inFlight) && performance.now() < deadline) await sleep(25);
      // A background workspace is read from disk by the active one. Its live events
      // can reach the shell before both the journal and derived index are durable.
      if (input.syncSessions === true) await app.flushSessionIndex();
      const restartable =
        !recovering &&
        inFlight === 0 &&
        !app.review.busy() &&
        !app.session.isBusy() &&
        !app.session
          .activity()
          .some(
            (task) => task.running || task.approvals || task.jobs || task.state?.questions?.length,
          ) &&
        !app.ideTerminal.tabs().some((tab) => tab.running);
      // A parked workspace stays loaded while something is still to come.
      respond(sink, requestId, { ok: true, restartable, scheduled: await schedules?.holds() });
      return;
    }
    if ((STORAGE_COMMANDS as readonly string[]).includes(input.type)) {
      respond(sink, requestId, { ok: true, ...(await migration.command(input.type)) });
      return;
    }
    if (!isCommandType(input.type)) {
      sink.send({
        type: "error",
        code: "invalid_input",
        message: `unknown command: ${input.type}`,
      });
      return;
    }
    inFlight += 1;
    const startedAt = performance.now();
    const track = input.type !== "telemetry.track";
    const handler = handlers[input.type as keyof typeof handlers];
    await Promise.resolve()
      .then(() => handler(input))
      .then(async (reply) => {
        if (REFRESH_AFTER.has(input.type)) {
          refreshTelemetryCache();
        }
        if (track) {
          telemetry.recordCommand(input, {
            ok: true,
            durationMs: performance.now() - startedAt,
            ...(reply !== undefined ? { reply } : {}),
          });
        }
        if (LIST_CHANGES.has(input.type)) broadcast({ type: "projects.changed" });
        if (reply !== undefined) respond(sink, requestId, { ok: true, ...reply });
        // A correlated command always gets exactly one response, even when its result streams.
        else if (requestId) respond(sink, requestId, { ok: true });
        if (REFRESH_AFTER.has(input.type)) {
          if (LOCAL_REFRESH_ONLY.has(input.type)) sink.send(await status());
          else await ready();
        }
      })
      .catch((error: unknown) => {
        if (track) {
          telemetry.recordCommand(input, {
            ok: false,
            durationMs: performance.now() - startedAt,
            error,
          });
        }
        fail(sink, requestId)(error);
      })
      .finally(() => {
        inFlight -= 1;
      });
  };

  let closing = false;
  const shutdown = async (): Promise<void> => {
    if (closing) return;
    closing = true;
    stdinReader.close();
    const watchdog = setTimeout(() => {
      lock.release();
      broker?.cleanupSync();
      process.exit(exitCode());
    }, SHUTDOWN_WATCHDOG_MS);
    watchdog.unref?.();
    try {
      const telemetryDone = telemetry.shutdown();
      await schedules?.dispose();
      await app.dispose().catch(() => undefined);
      lock.release();
      await broker?.close().catch(() => undefined);
      await Promise.allSettled([diagnostics.flush(), telemetryDone]);
    } finally {
      clearTimeout(watchdog);
    }
    process.exit(exitCode());
  };
  activeCleanup = () => void shutdown();

  const recovery = lines
    ? Promise.resolve({ interrupted: [], resumed: [] })
    : app.resumeInterrupted();
  buffering = false;
  releaseRuntime();
  writeLocal(await status());
  for (const queued of bufferedLines.splice(0)) handleLocalLine(queued);
  lines?.start();
  // Warm the repository map after the first status leaves so AST parsing never delays startup.
  if (!lines && !projectless && process.env.FLECTEN_NO_REPO_MAP !== "1")
    void startupRepoMap(cwd).catch(() => undefined);

  void recovery
    .catch(() => ({ interrupted: [] as string[], resumed: [] as string[] }))
    .then((result) => {
      recovering = false;
      schedules?.start();
      const startupMs = performance.now() - bootStartedAt;
      const launchTsRaw = Number(productEnv("LAUNCH_TS"));
      const electronStartupMs =
        Number.isFinite(launchTsRaw) && launchTsRaw > 0
          ? Math.max(0, Date.now() - launchTsRaw)
          : undefined;
      telemetry.recordStartup({
        startupMs,
        ...(electronStartupMs !== undefined ? { electronStartupMs } : {}),
        migrationNeeded,
        interruptedRunsCount: result.interrupted.length,
        resumedRunsCount: result.resumed.length,
      });
      if (result.interrupted.length > 0) broadcast({ type: "sessions.interrupted", ...result });
    });
}

const moduleEntry = process.argv[2] === "--module-host" ? process.argv[3] : undefined;
// batch_exec scripts run through the compiled agent binary, which has no separate bun CLI.
const scriptEntry = process.argv[2] === "--script-host" ? process.argv[3] : undefined;
// `flecten-agent host ...` is the flectend daemon and its command-line clients.
const hostArgs = process.argv[2] === "host" ? process.argv.slice(3) : undefined;
const serve = process.argv[2] === "--voice-host" ? () => runVoiceHost(process.argv.slice(3)) : main;
(hostArgs
  ? runHostCli(hostArgs).then((code) => process.exit(code))
  : scriptEntry
    ? import(pathToFileURL(scriptEntry).href).then(() => undefined)
    : moduleEntry
      ? runModuleHost(moduleEntry)
      : serve()
).catch((error: unknown) => {
  if (moduleEntry || scriptEntry || hostArgs) {
    process.stderr.write(`${redact(error instanceof Error ? error.message : String(error))}\n`);
    process.exitCode = 1;
    return;
  }
  writeLocal({
    type: "error",
    code: error instanceof ProjectLockedError ? "project_locked" : "startup_failed",
    message: error instanceof Error ? error.message : String(error),
  });
  process.exitCode = 1;
  process.stdin.destroy();
});
