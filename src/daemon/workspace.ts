import { randomUUID } from "node:crypto";
import { setTimeout as sleep } from "node:timers/promises";
import { parseCursor } from "../../shared/daemon-protocol.cjs";
import { isObject } from "../util/json";
import type { WireCommand } from "./command-check";
import { EventRing, type RingEntry, type RingLimits } from "./event-ring";
import { DaemonError } from "./problem";
import { RestartPolicy } from "./restart-policy";
import type { RuntimeProcess, RuntimeSpawner } from "./runtime-process";
import type { Retention, WorkspaceInfo, WorkspaceState } from "./schema";
import { agentExit, failedResponse, invalidInput, protocolError, type ResumeOutcome } from "./wire";

/** How long a dropped connection may come back before a `clients` runtime stops. */
export const RESUME_GRACE_MS = 10_000;
const EXITED = "agent exited before completing the request";
/** A locked project restarts on an explicit retry or a new task, never on a background poll. */
const RESTARTS_LOCKED: ReadonlySet<string> = new Set(["hello", "run"]);

export interface WorkspaceSink {
  readonly clientId: string;
  deliver(entry: RingEntry): void;
  live?(line: string, level: boolean): void;
  local?: boolean;
  onDetach?(): void;
  /** The workspace was closed: end the connection. */
  close(restarting?: boolean): void;
}

export interface Resumption extends ResumeOutcome {
  entries: RingEntry[];
}

export interface WorkspaceOptions {
  id: string;
  cwd: string;
  projectless: boolean;
  epoch: string;
  retain: Retention;
  lines?: boolean;
  location?: string;
  spawn: RuntimeSpawner;
  daemon?(
    command: WireCommand,
    requestId: string,
    stream: WorkspaceSink | undefined,
    workspace: Workspace,
  ): Promise<Record<string, unknown>> | undefined;
  observe?(workspace: Workspace, message: Record<string, unknown>): void;
  nextCursor: () => number;
  /** The daemon-wide cursor when the workspace opened: older positions cannot resume here. */
  floor: number;
  log(line: string): void;
  graceMs?: number;
  ring?: RingLimits;
  restartDelaysMs?: readonly number[];
}

type Owner =
  | { kind: "client"; clientId: string }
  | { kind: "waiter"; resolve(line: string): void; reject(error: Error): void };

/**
 * One workspace of the daemon: supervises its runtime process, routes every reply to the
 * client that asked, fans events out to all attached streams, and keeps the recent messages
 * for a connection that comes back. It holds no harness logic: it moves JSON lines.
 */
export class Workspace {
  readonly id: string;
  readonly cwd: string;
  readonly projectless: boolean;
  readonly location: string | undefined;
  readonly #options: WorkspaceOptions;
  readonly #ring: EventRing;
  readonly #sinks = new Set<WorkspaceSink>();
  readonly #pending = new Map<string, Owner>();
  readonly #backlog: { line: string; requestId: string | undefined }[] = [];
  readonly #restarts: RestartPolicy;
  #runtime: RuntimeProcess | null = null;
  #stopping: Promise<void> | null = null;
  #restart = false;
  #ready = false;
  #locked: string | null = null;
  #leases = 0;
  #bootCursor: number;
  #idleTimer: ReturnType<typeof setTimeout> | undefined;
  #closed = false;
  #draining = false;

  constructor(options: WorkspaceOptions) {
    this.id = options.id;
    this.cwd = options.cwd;
    this.projectless = options.projectless;
    this.location = options.location;
    this.#options = options;
    this.#ring = new EventRing(options.nextCursor, options.floor, options.ring);
    this.#restarts = new RestartPolicy(options.restartDelaysMs);
    this.#bootCursor = options.floor;
  }

  info(): WorkspaceInfo {
    const state: WorkspaceState =
      this.#locked !== null
        ? "locked"
        : this.#runtime === null
          ? "stopped"
          : this.#ready
            ? "running"
            : "starting";
    return {
      id: this.id,
      cwd: this.cwd,
      projectless: this.projectless,
      ...(this.#options.lines ? { lines: true as const } : {}),
      ...(this.#options.location ? { location: this.#options.location } : {}),
      state,
      clients: this.#sinks.size,
      cursor: this.#ring.head,
      bootCursor: this.#bootCursor,
      ...(this.#runtime === null ? {} : { pid: this.#runtime.pid }),
    };
  }

  /** Starts the runtime now. A `clients` workspace nobody attaches to stops after the grace. */
  open(): void {
    if (this.#closed) return;
    this.#locked = null;
    if (this.#stopping !== null) this.#restart = true;
    else if (this.#runtime === null) this.#spawn();
    if (this.#leases === 0) this.#armIdleStop();
  }

  /** What a returning stream missed, or why it has to reload state instead. */
  resume(after: string | undefined, clientId: string): Resumption {
    if (after === undefined) return { resumed: false, entries: [] };
    const position = parseCursor(after);
    if (position === null) return { resumed: false, reason: "invalid_cursor", entries: [] };
    if (position.epoch !== this.#options.epoch) {
      return { resumed: false, reason: "epoch_changed", entries: [] };
    }
    const entries = this.#ring.after(position.cursor, clientId);
    if (entries === null) return { resumed: false, reason: "cursor_expired", entries: [] };
    return { resumed: true, entries };
  }

  /**
   * Adds a stream. The returned function removes it: `released` says the client let go on
   * purpose, so a `clients` runtime stops at once instead of waiting for it to come back.
   */
  attach(sink: WorkspaceSink): (released: boolean) => void {
    this.#sinks.add(sink);
    this.#hold();
    let attached = true;
    return (released) => {
      if (!attached) return;
      attached = false;
      this.#sinks.delete(sink);
      sink.local = false;
      sink.onDetach?.();
      this.#release(released);
    };
  }

  retainTask() {
    this.#hold();
    return () => this.#release(false);
  }

  /** A command of an attached client; its reply comes back on that client's streams. */
  command(command: WireCommand, clientId: string, stream?: WorkspaceSink): void {
    const response = this.#options.daemon?.(command, command.requestId ?? "", stream, this);
    if (response) {
      if (command.requestId !== undefined)
        void response.then((reply) => this.reply(clientId, reply));
      return;
    }
    const refusal = this.#refusal(command, command.requestId);
    if (refusal !== null) {
      if (command.requestId !== undefined) {
        this.reply(clientId, failedResponse(command.requestId, refusal));
      } else if (this.#draining) {
        this.reply(clientId, invalidInput(refusal));
      }
      return;
    }
    if (command.requestId !== undefined) {
      this.#pending.set(command.requestId, { kind: "client", clientId });
    }
    this.#forward(JSON.stringify(command), command.requestId);
  }

  /** True while the runtime works on the command, so a client that lost its socket need not repeat it. */
  awaits(requestId: string): boolean {
    return this.#pending.has(requestId);
  }

  /** A command over plain HTTP: resolves with the `response` line of the runtime. */
  request(command: WireCommand, timeoutMs: number, clientId?: string): Promise<string> {
    const requestId = command.requestId ?? `http-${randomUUID()}`;
    const stream = clientId
      ? [...this.#sinks].find((s) => s.local && s.clientId === clientId)
      : undefined;
    const response = this.#options.daemon?.(command, requestId, stream, this);
    if (response) return response.then((reply) => JSON.stringify(reply));
    const refusal = this.#refusal(command, requestId);
    if (refusal !== null) return Promise.reject(new DaemonError(409, "command_refused", refusal));
    return this.#request(command, requestId, timeoutMs);
  }

  /** Block new commands before asking the live runtime, not a stale status snapshot. */
  async prepareRestart(): Promise<boolean> {
    if (this.location && this.location !== "server") return true;
    // Settings performs a burst of reads as it opens. Let them finish before closing the gate.
    const deadline = performance.now() + 1_750;
    while (this.#pending.size && performance.now() < deadline) await sleep(25);
    this.#draining = true;
    if (
      this.#closed ||
      this.#stopping ||
      this.#restarts.pending ||
      this.#pending.size ||
      this.#backlog.length
    )
      return false;
    return this.restartable();
  }

  async restartable(): Promise<boolean> {
    if (this.location && this.location !== "server") return true;
    if (!this.#runtime) return true;
    if (!this.#ready) return false;
    const probe = { type: "status", forRestart: true };
    const line = await this.#request(probe, `restart-${randomUUID()}`, 2_000);
    const reply: unknown = JSON.parse(line);
    return isObject(reply) && reply.ok === true && reply.restartable === true;
  }

  cancelRestart(): void {
    this.#draining = false;
  }

  #request(command: WireCommand, requestId: string, timeoutMs: number): Promise<string> {
    this.#hold();
    return new Promise<string>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#pending.delete(requestId);
        reject(new DaemonError(504, "command_timeout", `no response within ${timeoutMs} ms`));
      }, timeoutMs);
      this.#pending.set(requestId, {
        kind: "waiter",
        resolve: (line) => {
          clearTimeout(timer);
          resolve(line);
        },
        reject: (error) => {
          clearTimeout(timer);
          reject(error);
        },
      });
      if (command.type === "run" && command.origin === "lines")
        this.#options.observe?.(this, command);
      this.#forward(JSON.stringify({ ...command, requestId }), requestId);
    }).finally(() => this.#release(false));
  }

  /** A message for one client only, such as the refusal of its own command. */
  reply(clientId: string, message: Record<string, unknown>): void {
    this.#deliver(this.#ring.append(JSON.stringify(message), clientId));
  }

  /** A daemon message for every stream of the workspace. */
  announce(message: Record<string, unknown>): void {
    this.#broadcast(JSON.stringify(message));
  }

  live(line: string, level: boolean) {
    for (const sink of this.#sinks) sink.live?.(line, level);
  }

  /** Ends every stream and stops the runtime for good. */
  async close(restarting = false): Promise<void> {
    this.#closed = true;
    clearTimeout(this.#idleTimer);
    this.#restarts.cancel();
    for (const sink of [...this.#sinks]) sink.close(restarting);
    await this.#stopRuntime();
    this.#failPending();
  }

  #refusal(command: WireCommand, requestId: string | undefined): string | null {
    if (this.#closed) return "workspace is closed";
    if (this.#draining) return "daemon is restarting";
    if (this.#locked !== null) {
      if (!RESTARTS_LOCKED.has(command.type)) return this.#locked;
      this.#locked = null;
    }
    if (requestId !== undefined && this.#pending.has(requestId)) {
      return "requestId is already in flight";
    }
    return null;
  }

  #forward(line: string, requestId?: string): void {
    if (this.#stopping !== null) {
      this.#backlog.push({ line, requestId });
      return;
    }
    if (this.#runtime === null) this.#spawn();
    this.#runtime?.send(line);
  }

  #spawn(): void {
    this.#ready = false;
    this.#restarts.cancel();
    this.#bootCursor = this.#ring.head;
    try {
      const runtime: RuntimeProcess = this.#options.spawn(this.cwd, this.projectless, {
        line: (line) => this.#onLine(line),
        oversize: () => this.#broadcast(JSON.stringify(protocolError())),
        stderr: (line) => this.#options.log(`[${this.id}] ${line}`),
        exit: (code, signal) => this.#onExit(runtime, code, signal),
      });
      this.#runtime = runtime;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      this.#options.log(`[${this.id}] runtime did not start: ${message}`);
      this.#failPending();
      this.#broadcast(JSON.stringify(agentExit(null, null, message)));
      this.#restartUnattended();
    }
  }

  #onLine(line: string): void {
    let message: unknown;
    try {
      message = JSON.parse(line);
    } catch {
      message = undefined;
    }
    if (!isObject(message)) {
      this.#broadcast(JSON.stringify(protocolError()));
      return;
    }
    this.#options.observe?.(this, message);
    if (this.#options.lines && message.type === "lines.push") return;
    if (message.type === "response" && typeof message.requestId === "string") {
      const owner = this.#pending.get(message.requestId);
      if (owner === undefined) return;
      this.#pending.delete(message.requestId);
      if (owner.kind === "waiter") owner.resolve(line);
      else this.#deliver(this.#ring.append(line, owner.clientId));
      return;
    }
    if (
      message.type === "error" &&
      message.code === "project_locked" &&
      typeof message.message === "string"
    ) {
      this.#locked = message.message;
    } else if (message.type === "error" && message.code === "startup_failed") {
      this.#options.log(`[${this.id}] runtime did not start: ${String(message.message)}`);
    } else if (message.type === "status") {
      this.#locked = null;
      this.#ready = true;
      this.#restarts.recovered();
    }
    // A picture of the browser is only good now: never kept for a client to catch up on.
    const { event } = message;
    if (message.type === "browser.event" && isObject(event) && event.kind === "frame") {
      this.live(line, true);
      return;
    }
    this.#broadcast(line);
  }

  #onExit(runtime: RuntimeProcess, code: number | null, signal: string | null): void {
    if (this.#runtime !== runtime) return;
    const asked = this.#stopping !== null;
    this.#runtime = null;
    this.#ready = false;
    // What came in while the runtime was stopping goes to the next one, which answers it.
    this.#failPending(new Set(this.#backlog.map(({ requestId }) => requestId)));
    const message = agentExit(code, signal);
    if (!this.location) this.#options.observe?.(this, message);
    if (asked) return;
    this.#broadcast(JSON.stringify(message));
    this.#restartUnattended();
  }

  /**
   * An `always` workspace may have nobody attached to notice the crash and send the command
   * that starts the runtime again, so the daemon brings it back itself.
   */
  #restartUnattended(): void {
    if (this.#options.retain !== "always" || this.#closed || this.#locked !== null) return;
    const planned = this.#restarts.schedule(() => {
      const idle = this.#runtime === null && this.#stopping === null;
      if (idle && !this.#closed && this.#locked === null) this.#spawn();
    });
    if (!planned) this.#options.observe?.(this, { type: "runtime.exhausted" });
    if (!planned) this.#options.log(`[${this.id}] runtime keeps exiting; waiting for a command`);
  }

  #failPending(waiting: ReadonlySet<string | undefined> = new Set()): void {
    for (const [requestId, owner] of [...this.#pending]) {
      if (waiting.has(requestId)) continue;
      this.#pending.delete(requestId);
      if (owner.kind === "waiter") owner.reject(new DaemonError(502, "runtime_exited", EXITED));
      else this.reply(owner.clientId, failedResponse(requestId, EXITED));
    }
  }

  #broadcast(line: string): void {
    this.#deliver(this.#ring.append(line));
  }

  #deliver(entry: RingEntry): void {
    for (const sink of this.#sinks) {
      if (entry.clientId === undefined || entry.clientId === sink.clientId) sink.deliver(entry);
    }
  }

  #stopRuntime(): Promise<void> {
    if (this.#stopping !== null) return this.#stopping;
    const runtime = this.#runtime;
    this.#restarts.cancel();
    if (runtime === null) return Promise.resolve();
    const stopping = runtime.stop().then(() => {
      this.#stopping = null;
      const again = this.#restart || this.#backlog.length > 0;
      this.#restart = false;
      if (this.#closed || !again) {
        this.#backlog.length = 0;
        return;
      }
      this.#spawn();
      for (const { line } of this.#backlog.splice(0)) this.#runtime?.send(line);
    });
    this.#stopping = stopping;
    return stopping;
  }

  #hold(): void {
    this.#leases += 1;
    clearTimeout(this.#idleTimer);
  }

  #release(now: boolean): void {
    this.#leases -= 1;
    if (this.#leases > 0 || this.#closed || this.#options.retain !== "clients") return;
    if (now) void this.#stopRuntime();
    else this.#armIdleStop();
  }

  /** Nobody watching is no reason to cut off an agent at work: a busy runtime is asked again later. */
  async #stopIdle(): Promise<void> {
    const idle = await this.restartable().catch(() => true);
    if (this.#leases > 0 || this.#closed) return;
    if (idle) await this.#stopRuntime();
    else this.#armIdleStop();
  }

  #armIdleStop(): void {
    if (this.#options.retain !== "clients") return;
    clearTimeout(this.#idleTimer);
    this.#idleTimer = setTimeout(() => {
      if (this.#leases === 0) void this.#stopIdle();
    }, this.#options.graceMs ?? RESUME_GRACE_MS);
    this.#idleTimer.unref?.();
  }
}
