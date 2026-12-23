import { randomUUID } from "node:crypto";
import { mkdir } from "node:fs/promises";
import { hostname } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import {
  ComputerFoldersSchema,
  ComputerIdSchema,
  type ComputerLoad,
  type ComputersState,
} from "../../shared/computers";
import { SERVER_COMMANDS } from "../app/server-commands";
import { commandTimeout, type WireCommand } from "../daemon/command-check";
import { notFound } from "../daemon/http";
import { DaemonError } from "../daemon/problem";
import type { RuntimeSpawner } from "../daemon/runtime-process";
import { ProblemSchema } from "../daemon/schema";
import { computersChanged, failedResponse } from "../daemon/wire";
import type { Workspace } from "../daemon/workspace";
import { type WorkspaceRegistry, workspaceId } from "../daemon/workspaces";
import { MoveError } from "../move/error";
import { redact } from "../util/redact";
import { Adding, Host } from "./adding";
import { Connection, type ConnectionOptions, type Network } from "./connection";
import { Forwards } from "./forwards";
import { Led } from "./led";
import { watchLoad } from "./load";
import { Moves } from "./moves";
import { PEER_TIMEOUT_MS } from "./pairing";
import { type ComputerRuntime, computerRuntime, proxyPeer } from "./runtime";
import { sshHosts } from "./ssh";
import { ComputerStore, type SavedComputer } from "./store";

const RELAYED_MS = 120_000;
const LINKED: ReadonlySet<string> = new Set(SERVER_COMMANDS);

const Id = z.object({ id: ComputerIdSchema });
const Path = z.string().min(1).max(4096);
const Pair = z.object({ url: z.string().min(1).max(2048), code: z.string().max(64).optional() });
const Ssh = z.object({ host: Host, install: z.boolean().optional() });
const Rename = Id.extend({ name: z.string().trim().min(1).max(80) });
const Retry = z.object({ id: ComputerIdSchema.optional() });
const Folders = Id.extend({ path: Path.optional() });
const Project = Id.extend({ path: Path });
const Added = z.object({ project: z.object({ path: z.string(), name: z.string() }) });
const Known = z.object({ known: z.record(ComputerIdSchema, z.number()).optional() });

type Handler = (command: WireCommand) => Record<string, unknown> | Promise<Record<string, unknown>>;

export interface ComputersOptions {
  profile: string;
  version: string;
  epoch: string;
  env: Readonly<Record<string, string | undefined>>;
  registry(): WorkspaceRegistry;
  announce(message: Record<string, unknown>): void;
  /** Told at once about every change of a connection, unlike the throttled announcement. */
  observe?(): void;
  projects(): Promise<unknown[]>;
  /** Agents at work on this computer. */
  running(): number;
  /** A move changed the folders or chats of this computer. */
  refresh(): void;
  network?: Network | undefined;
  log(line: string): void;
}

/** The added computers of this daemon: their connections, folders and the `computers.*` commands. */
export class Computers {
  readonly #store: ComputerStore;
  readonly #connections = new Map<string, Connection>();
  readonly #runtimes = new Map<string, ComputerRuntime>();
  readonly #adder: Adding;
  readonly #moves: Moves;
  readonly #led: Led;
  readonly #forwards = new Forwards();
  readonly #busy = new Set<Promise<unknown>>();
  readonly #stop = new AbortController();
  #announce: ReturnType<typeof setTimeout> | undefined;
  #announced = "";
  /** Load of this computer, read only while some other one is online. */
  #load: ComputerLoad | null = null;
  #unwatch: (() => void) | undefined;

  constructor(private readonly options: ComputersOptions) {
    this.#store = new ComputerStore(options.profile, options.log);
    for (const entry of this.#store.entries())
      this.#connections.set(entry.saved.id, new Connection(entry, this.#link()));
    this.#adder = new Adding({
      epoch: options.epoch,
      env: options.env,
      signal: this.#stop.signal,
      connections: () => [...this.#connections.values()],
      announce: options.announce,
      add: (saved, secret) => this.#add(saved, secret),
    });
    this.#moves = new Moves({
      profile: options.profile,
      registry: options.registry,
      connection: (id) => this.#connections.get(id),
      announce: options.announce,
      refresh: options.refresh,
      log: options.log,
    });
    this.#led = new Led({
      profile: options.profile,
      registry: options.registry,
      connection: (id) => this.#connections.get(id),
      connections: () => this.#connections.values(),
      running: options.running,
      load: () => this.#load,
      log: options.log,
    });
    Object.assign(
      this.#commands,
      this.#moves.commands,
      this.#forwards.commands((id) => this.#connection(id)),
    );
  }

  start() {
    for (const connection of this.#connections.values()) connection.start();
    this.#moves.start();
    this.#led.changed();
  }

  /** Before the runtimes close: what is under way stops here and goes on in the next daemon. */
  halt() {
    this.#moves.halt();
  }

  async stop() {
    this.#stop.abort();
    clearTimeout(this.#announce);
    this.#unwatch?.();
    await Promise.allSettled([
      this.#moves.stop(),
      this.#led.stop(),
      this.#forwards.stop(),
      ...this.#busy,
      ...[...this.#connections.values()].map((connection) => connection.stop()),
    ]);
    await this.#store.stop();
  }

  /** The added computers as they are now: what they list and what runs there. */
  connections() {
    return this.#connections.values();
  }

  spawn(location: string): RuntimeSpawner {
    const connection = this.#connection(location);
    return (cwd, projectless, handlers) => {
      const runtime = computerRuntime(connection, cwd, projectless, handlers);
      this.#runtimes.set(workspaceId(`${location}:${cwd}`), runtime);
      return runtime;
    };
  }

  /** Answers what never reaches a runtime; undefined lets the command go its usual way. */
  command(command: WireCommand, requestId: string, workspace: Workspace) {
    const there = workspace.location !== undefined && workspace.location !== "server";
    let handler: Handler | undefined;
    if (Object.hasOwn(this.#commands, command.type)) handler = this.#commands[command.type];
    else if (there && command.type === "projects.list")
      handler = async () => ({ projects: await this.options.projects() });
    else if (there && LINKED.has(command.type)) return this.#track(this.#relay(command, requestId));
    if (!handler) return;
    return this.#track(this.#answer(handler, command, requestId));
  }

  /** What a runtime here asks about the chats it leads on other computers. */
  led(input: unknown, signal: AbortSignal) {
    return this.#led.handle(input, signal);
  }

  /** Events of the folders of this computer: a run that ended may free a leader. */
  observe(message: Record<string, unknown>) {
    this.#led.observe(message);
  }

  /** Uploads and protocol requests of a folder that lives on another computer. */
  proxy(workspace: Workspace, request: Request, rest: string) {
    const connection = this.#connections.get(workspace.location ?? "");
    if (!connection) throw notFound();
    const { id, cwd, projectless } = workspace;
    const peer = this.#runtimes.get(id)?.peerId();
    return proxyPeer(connection, { cwd, projectless, peer }, request, rest, this.#stop.signal);
  }

  readonly #commands: Record<string, Handler> = {
    "computers.list": () => ({ ...this.#state() }),
    "computers.projects": (command) => {
      const { known } = Known.parse(command);
      const connections = [...this.#connections.values()];
      return { computers: connections.map((entry) => entry.listed(known?.[entry.saved.id])) };
    },
    "computers.pair": async (command) => {
      const { url, code } = Pair.parse(command);
      return { computer: (await this.#adder.pair(url, code)).computer() };
    },
    "computers.ssh.hosts": async () => ({ hosts: await sshHosts() }),
    "computers.ssh": async (command) => {
      const { host, install } = Ssh.parse(command);
      return { computer: (await this.#adder.ssh(host, install === true)).computer() };
    },
    "computers.update": async (command) => {
      const connection = this.#connection(Id.parse(command).id);
      await this.#adder.update(connection);
      return { computer: connection.computer() };
    },
    "computers.rename": async (command) => {
      const { id, name } = Rename.parse(command);
      const connection = this.#connection(id);
      await connection.update({ name, named: true });
      this.#changed();
      return { computer: connection.computer() };
    },
    "computers.retry": (command) => {
      const { id } = Retry.parse(command);
      const chosen = id ? [this.#connection(id)] : [...this.#connections.values()];
      for (const connection of chosen) connection.retry();
      return {};
    },
    "computers.wake": async (command) => {
      await this.#connection(Id.parse(command).id).wake();
      return {};
    },
    "computers.remove": async (command) => {
      const connection = this.#connection(Id.parse(command).id);
      const { id } = connection.saved;
      const registry = this.options.registry();
      for (const workspace of registry.list())
        if (workspace.location === id) {
          await registry.close(workspace.id, true);
          this.#runtimes.delete(workspace.id);
        }
      await this.#store.remove(id);
      this.#connections.delete(id);
      this.#moves.removed(id);
      await this.#forwards.close(id);
      this.#changed();
      await connection.unpair();
      await connection.stop();
      return {};
    },
    "computers.folders": async (command) => {
      const { id, path } = Folders.parse(command);
      const query = path === undefined ? "" : `?path=${encodeURIComponent(path)}`;
      const listed = await this.#peer(id, "GET", `/api/computer/folders${query}`);
      return { ...ComputerFoldersSchema.parse(listed) };
    },
    "computers.projects.add": async (command) => {
      const { id, path } = Project.parse(command);
      return Added.parse(await this.#peer(id, "POST", "/api/computer/projects", { path }));
    },
  };

  #link(): ConnectionOptions {
    const { epoch, env, log, network } = this.options;
    return { epoch, env, log, network, store: this.#store, changed: () => this.#changed() };
  }

  #connection(id: string) {
    const connection = this.#connections.get(id);
    if (!connection)
      throw new DaemonError(409, "command_refused", "This computer is not in the list.");
    return connection;
  }

  #track<T>(work: Promise<T>) {
    this.#busy.add(work);
    void work.catch(() => undefined).finally(() => this.#busy.delete(work));
    return work;
  }

  async #answer(handler: Handler, command: WireCommand, requestId: string) {
    try {
      return { type: "response", requestId, ok: true, ...(await handler(command)) };
    } catch (error) {
      const message =
        error instanceof z.ZodError
          ? "Invalid computers request."
          : error instanceof Error
            ? error.message
            : String(error);
      const reason =
        error instanceof MoveError
          ? error.code
          : error instanceof DaemonError
            ? error.reason
            : undefined;
      return { ...failedResponse(requestId, message), ...(reason ? { code: reason } : {}) };
    }
  }

  /** The link to the server belongs to this computer, so a local folder runs those commands. */
  async #relay(command: WireCommand, requestId: string): Promise<Record<string, unknown>> {
    try {
      const cwd = join(this.options.profile, "projectless");
      await mkdir(cwd, { recursive: true });
      const workspace = this.options.registry().open({ cwd, projectless: true });
      const reply = await workspace.request(
        { ...command, requestId: requestId || randomUUID() },
        commandTimeout(command.type, RELAYED_MS),
      );
      return { ...z.record(z.string(), z.unknown()).parse(JSON.parse(reply)), requestId };
    } catch (error) {
      return failedResponse(requestId, error instanceof Error ? error.message : String(error));
    }
  }

  async #peer(id: string, method: string, path: string, body?: unknown): Promise<unknown> {
    const response = await this.#connection(id).call(method, path, {
      ...(body === undefined
        ? {}
        : { headers: { "content-type": "application/json" }, body: JSON.stringify(body) }),
    });
    if (response.ok) return response.json();
    const problem = ProblemSchema.safeParse(await response.json().catch(() => undefined));
    throw new DaemonError(
      409,
      "command_refused",
      problem.success ? problem.data.detail : `The computer answered ${response.status}.`,
    );
  }

  /** Saves a newly paired computer and waits a while for it to come online. */
  async #add(saved: SavedComputer, secret: string) {
    await this.#store.save(saved, secret);
    // A daemon that began to stop must not be left with a connection nobody ends.
    this.#stop.signal.throwIfAborted();
    const connection = new Connection({ saved, secret, projects: [] }, this.#link());
    this.#connections.set(saved.id, connection);
    connection.start();
    this.#changed();
    const patience = AbortSignal.any([this.#stop.signal, AbortSignal.timeout(PEER_TIMEOUT_MS)]);
    await connection.whenOnline(patience).catch(() => undefined);
    return connection;
  }

  #state(): ComputersState {
    return {
      self: { name: hostname(), version: this.options.version, load: this.#load },
      computers: [...this.#connections.values()].map((connection) => connection.computer()),
    };
  }

  #watchSelf() {
    const needed = [...this.#connections.values()].some(({ status }) => status === "online");
    if (needed === !!this.#unwatch) return;
    if (needed)
      this.#unwatch = watchLoad(this.options.running, (load) => {
        this.#load = load;
        this.#changed();
      });
    else {
      this.#unwatch?.();
      this.#unwatch = undefined;
      this.#load = null;
    }
  }

  /** Announces at most every 50 ms, and not for latency or the time a computer was last seen. */
  #changed() {
    if (this.#stop.signal.aborted) return;
    this.#watchSelf();
    this.options.observe?.();
    this.#led.changed();
    this.#announce ??= setTimeout(() => {
      this.#announce = undefined;
      try {
        const state = this.#state();
        const key = JSON.stringify([
          state.self.load,
          state.computers.map((computer) => ({ ...computer, latencyMs: null, lastSeenAt: null })),
        ]);
        if (key === this.#announced) return;
        this.#announced = key;
        this.options.announce(computersChanged(state));
      } catch (error) {
        this.options.log(`computers: ${redact(String(error))}`);
      }
    }, 50);
  }
}
