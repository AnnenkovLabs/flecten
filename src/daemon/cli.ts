import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { renderUnicodeCompact } from "uqr";
import { z } from "zod";
import { waitForReplacement } from "../../shared/daemon-protocol.cjs";
import { productEnv } from "../../shared/environment.cjs";
import { canonicalPath } from "../util/canonical-path";
import { isObject } from "../util/json";
import { redact } from "../util/redact";
import { type LocatedDaemon, locateDaemon } from "./client";
import { runHost, serveChild } from "./host";
import { type Retention, RetentionSchema } from "./schema";

const STOP_WAIT_MS = 10_000;
const ServerReply = z.object({ value: z.object({ project: z.object({ path: z.string() }) }) });

/** What the host commands touch outside themselves, so tests can stand in for the process. */
export interface HostIo {
  out(text: string): void;
  err(text: string): void;
  env: Readonly<Record<string, string | undefined>>;
  cwd: string;
  /** Resolves when the daemon should stop: a signal, or its owner closing stdin. */
  stopRequested(owned: boolean): Promise<void>;
  /** Runs `cleanup` when the process exits without a graceful stop. */
  atExit(cleanup: () => void): void;
  /** Ends `tail`. */
  signal?: AbortSignal;
}

const processIo: HostIo = {
  out: (text) => {
    process.stdout.write(text);
  },
  err: (text) => {
    process.stderr.write(text);
  },
  env: process.env,
  cwd: process.cwd(),
  stopRequested: (owned) =>
    new Promise<void>((done) => {
      process.once("SIGINT", () => done());
      process.once("SIGTERM", () => done());
      if (!owned) return;
      // The owner holds the other end of stdin: when it goes away, so does the daemon.
      process.stdin.once("end", () => done());
      process.stdin.once("close", () => done());
      process.stdin.resume();
    }),
  atExit: (cleanup) => {
    process.once("exit", cleanup);
  },
};

const HELP = [
  "Flecten host: the headless core (flectend) and its command-line clients",
  "",
  "Usage:",
  "  flecten host start [--port <n>] [--retain clients|always] [--open <dir>] [--server]",
  "  flecten host clone <git url> [--name <name>]",
  "  flecten host status [--json]",
  "  flecten host remote status|enable|disable|pair|devices|revoke <id>",
  "  flecten host remote computer [--no-code]",
  "  flecten host restart",
  "  flecten host stop",
  "  flecten host send '<command json>' [--cwd <dir>]",
  "  flecten host tail [--cwd <dir>]",
  "  flecten host close [--cwd <dir>]",
  "",
  "Options:",
  "  --profile <dir>     Settings profile to serve (default: FLECTEN_PROFILE or ~/.flecten)",
  "  --port <n>          Loopback port for start (default: a free port)",
  "  --retain <mode>     clients: a workspace stops when nobody is attached;",
  "                      always: it keeps working until closed (default for start)",
  "  --server            Run as a Flecten server for linked computers and phones",
  "  --name <name>       Folder name of a cloned server project",
  "  --owned             Stop when the starting process closes stdin (used by the desktop app)",
  "  --open <dir>        Workspace to start together with the host",
  "  --cwd <dir>         Workspace for send, tail and close (default: current directory)",
  "  --projectless       Treat the workspace as a chat without a project",
  "  --json              Machine-readable status",
  "  --no-code           Skip pairing for remote computer",
].join("\n");

class UsageError extends Error {}

interface HostFlags {
  profile: string;
  port?: number;
  retain?: Retention;
  owned: boolean;
  service?: boolean;
  server: boolean;
  name?: string;
  open?: string;
  cwd?: string;
  projectless: boolean;
  json: boolean;
  noCode: boolean;
  positional: string[];
}

function parseFlags(argv: readonly string[], io: HostIo): HostFlags {
  const flags: HostFlags = {
    profile: productEnv("PROFILE", io.env)?.trim() || join(homedir(), ".flecten"),
    owned: false,
    server: false,
    projectless: false,
    json: false,
    noCode: false,
    positional: [],
  };
  let explicit = (productEnv("PROFILE", io.env)?.trim() ?? "") !== "";
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index] ?? "";
    const value = (): string => {
      index += 1;
      const next = argv[index];
      if (next === undefined) throw new UsageError(`Missing value for ${arg}`);
      return next;
    };
    if (arg === "--owned") flags.owned = true;
    else if (arg === "--projectless") flags.projectless = true;
    else if (arg === "--service") flags.service = true;
    else if (arg === "--server") flags.server = true;
    else if (arg === "--name") flags.name = value();
    else if (arg === "--json") flags.json = true;
    else if (arg === "--no-code") flags.noCode = true;
    else if (arg === "--profile") {
      flags.profile = value();
      explicit = true;
    } else if (arg === "--open") flags.open = value();
    else if (arg === "--cwd") flags.cwd = value();
    else if (arg === "--port") {
      const port = Number(value());
      if (!Number.isInteger(port) || port < 0 || port > 65_535) {
        throw new UsageError("Invalid --port: expected 0 to 65535");
      }
      flags.port = port;
    } else if (arg === "--retain") {
      const retain = RetentionSchema.safeParse(value());
      if (!retain.success) throw new UsageError("Invalid --retain: expected clients or always");
      flags.retain = retain.data;
    } else if (arg.startsWith("-")) throw new UsageError(`Unknown option: ${arg}`);
    else flags.positional.push(arg);
  }
  // A server keeps its own profile unless told otherwise: /var/lib/flecten as root, else in the home folder.
  if (flags.server && !explicit)
    flags.profile =
      process.getuid?.() === 0 ? "/var/lib/flecten" : join(homedir(), ".flecten-server");
  flags.profile = resolve(io.cwd, flags.profile);
  return flags;
}

function workspaceDirectory(flags: HostFlags, io: HostIo): string {
  return resolve(io.cwd, flags.cwd ?? ".");
}

async function start(flags: HostFlags, io: HostIo): Promise<number> {
  return runHost(
    {
      profile: flags.profile,
      owned: flags.owned,
      service: flags.service,
      server: flags.server,
      port: flags.port,
      retain: flags.retain,
      workspaces:
        flags.open === undefined
          ? []
          : [{ cwd: resolve(io.cwd, flags.open), projectless: flags.projectless }],
    },
    io,
  );
}

async function restart(daemon: LocatedDaemon, flags: HostFlags, io: HostIo): Promise<number> {
  if (!daemon.hello.capabilities.restart) throw new Error("this host does not support restart");
  await daemon.client.restart(
    io.signal ? AbortSignal.any([io.signal, AbortSignal.timeout(5_000)]) : undefined,
  );
  const ready = await waitForReplacement(
    daemon.record,
    () => locateDaemon(flags.profile),
    io.signal,
  );
  io.out(`flectend restarted (pid ${ready.pid})\n`);
  return 0;
}

async function status(daemon: LocatedDaemon, flags: HostFlags, io: HostIo): Promise<number> {
  const { client, hello, record } = daemon;
  const workspaces = await client.workspaces();
  if (flags.json) {
    io.out(`${JSON.stringify({ ...hello, url: record.url, workspaces })}\n`);
    return 0;
  }
  io.out(
    `flectend ${hello.version} (protocol ${hello.protocolVersion}) pid ${hello.pid} at ${record.url}\n`,
  );
  io.out(`retain ${hello.retain}${hello.owned ? ", owned by its starter" : ""}\n`);
  if (workspaces.length === 0) io.out("no open workspaces\n");
  for (const workspace of workspaces) {
    const mode = workspace.projectless ? " (no project)" : "";
    io.out(
      `${workspace.id}  ${workspace.state.padEnd(8)}  clients ${workspace.clients}  ${workspace.cwd}${mode}\n`,
    );
  }
  return 0;
}

async function stop(daemon: LocatedDaemon, flags: HostFlags, io: HostIo): Promise<number> {
  await daemon.client.shutdown();
  const deadline = Date.now() + STOP_WAIT_MS;
  while (Date.now() < deadline) {
    if ((await locateDaemon(flags.profile).catch(() => null)) === null) {
      io.out("flectend stopped\n");
      return 0;
    }
    await sleep(100);
  }
  io.err("flectend did not stop in time\n");
  return 1;
}

async function send(daemon: LocatedDaemon, flags: HostFlags, io: HostIo): Promise<number> {
  const text = flags.positional[0];
  if (text === undefined) throw new UsageError('send needs a command, like \'{"type":"status"}\'');
  let command: unknown;
  try {
    command = JSON.parse(text);
  } catch {
    throw new UsageError("the command is not valid JSON");
  }
  if (!isObject(command)) throw new UsageError("the command must be a JSON object");
  const workspace = await daemon.client.open(workspaceDirectory(flags, io), flags.projectless);
  const reply = await daemon.client.send(workspace.id, command);
  io.out(`${JSON.stringify(reply)}\n`);
  return reply.ok === true ? 0 : 1;
}

async function tail(daemon: LocatedDaemon, flags: HostFlags, io: HostIo): Promise<number> {
  const workspace = await daemon.client.open(workspaceDirectory(flags, io), flags.projectless);
  try {
    const options = io.signal === undefined ? {} : { signal: io.signal };
    for await (const event of daemon.client.events(workspace.id, options)) {
      io.out(`${event.data}\n`);
    }
  } catch (error) {
    if (io.signal?.aborted !== true) throw error;
  }
  return 0;
}

async function close(daemon: LocatedDaemon, flags: HostFlags, io: HostIo): Promise<number> {
  const cwd = canonicalPath(workspaceDirectory(flags, io));
  const target = (await daemon.client.workspaces()).find((workspace) => workspace.cwd === cwd);
  if (target === undefined) {
    io.err(`${cwd} is not open\n`);
    return 1;
  }
  await daemon.client.close(target.id);
  io.out(`closed ${target.id}\n`);
  return 0;
}

async function remote(daemon: LocatedDaemon, flags: HostFlags, io: HostIo) {
  const [action, id] = flags.positional;
  if (
    !action ||
    !["status", "enable", "disable", "pair", "devices", "revoke", "computer"].includes(action) ||
    flags.positional.length !== (action === "revoke" ? 2 : 1)
  )
    throw new UsageError("expected remote status|enable|disable|pair|devices|revoke <id>|computer");
  if (action === "computer") {
    const { port, code } = await daemon.client.remoteComputer(flags.noCode, io.signal);
    io.out(`${JSON.stringify({ port, code, version: daemon.hello.version })}\n`);
    return 0;
  }
  const reply = await daemon.client.remote(action, id, io.signal);
  if ("code" in reply) {
    io.out(`${reply.code}\n`);
    for (const link of reply.links) io.out(`${link.url}\n`);
    if (reply.links[0]) io.out(`${renderUnicodeCompact(reply.links[0].url)}\n`);
  } else io.out(`${JSON.stringify(action === "devices" ? reply.devices : reply, null, 2)}\n`);
  return 0;
}

async function clone(daemon: LocatedDaemon, flags: HostFlags, io: HostIo) {
  const [url] = flags.positional;
  if (!url || flags.positional.length !== 1)
    throw new UsageError("expected clone <git url> [--name <name>]");
  const reply = ServerReply.parse(
    await daemon.client.call(
      "POST",
      "/v1/server/command",
      { command: { type: "server.clone", url, ...(flags.name ? { name: flags.name } : {}) } },
      io.signal,
    ),
  );
  io.out(`${reply.value.project.path}\n`);
  return 0;
}

type ClientCommand = (daemon: LocatedDaemon, flags: HostFlags, io: HostIo) => Promise<number>;
const CLIENT_COMMANDS: Readonly<Record<string, ClientCommand>> = {
  status,
  remote,
  clone,
  restart,
  stop,
  send,
  tail,
  close,
};

/** `flecten host <command>`: runs the daemon or talks to the one of the profile. */
export async function runHostCli(argv: readonly string[], io: HostIo = processIo): Promise<number> {
  const [command, ...rest] = argv;
  if (command === undefined || command === "help" || command === "-h" || command === "--help") {
    io.out(`${HELP}\n`);
    return command === undefined ? 2 : 0;
  }
  try {
    if (command === "serve" && process.send) return await serveChild(io);
    const flags = parseFlags(rest, io);
    if (command === "start") return await start(flags, io);
    const run = Object.hasOwn(CLIENT_COMMANDS, command) ? CLIENT_COMMANDS[command] : undefined;
    if (run === undefined) throw new UsageError(`Unknown host command: ${command}`);
    const daemon = await locateDaemon(flags.profile);
    if (daemon === null) {
      io.err("flectend is not running for this profile\n");
      return 1;
    }
    return await run(daemon, flags, io);
  } catch (error) {
    io.err(`${redact(error instanceof Error ? error.message : String(error))}\n`);
    return error instanceof UsageError ? 2 : 1;
  }
}
