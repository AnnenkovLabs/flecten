import { hostname } from "node:os";
import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import { readProjectIndex } from "../../shared/project-index.cjs";
import { REMOTE_COOKIE } from "../../shared/remote";
import {
  LINK_CALLS,
  type LinkErrorCode,
  type LinkFrame,
  LinkFrameSchema,
  type ServerLinkState,
} from "../../shared/server";
import { commandTimeout } from "../daemon/command-check";
import type { ObservedWorkspace } from "../daemon/lines";
import { DaemonError } from "../daemon/problem";
import type { RuntimeHandlers, RuntimeProcess } from "../daemon/runtime-process";
import { ProblemSchema } from "../daemon/schema";
import { failedResponse } from "../daemon/wire";
import type { WorkspaceRegistry } from "../daemon/workspaces";
import { redact } from "../util/redact";
import { LinkStore } from "./link-store";

const PING_MS = 25_000;
const BACKOFF_SECONDS = [1, 2, 4, 8, 30] as const;
const FORWARD_TIMEOUT_MS = 120_000;
const CONNECT_TIMEOUT_MS = 15_000;
const callable: ReadonlySet<string> = new Set(LINK_CALLS);

export interface LinkClientOptions {
  profile: string;
  version: string;
  registry: WorkspaceRegistry;
  commandTimeoutMs: number;
  /** Told about every change of `state()`. */
  changed(state: ServerLinkState): void;
  /** The link is up and the server's folders are known. */
  online(): void;
}

/** The personal Atlas of the server is the space "server" here, never this computer's "personal". */
function atServerSpace(message: Record<string, unknown>) {
  return message.type === "atlas.changed" && message.space === "personal"
    ? { ...message, space: "server" }
    : message;
}

type Frame<T extends LinkFrame["type"]> = Extract<LinkFrame, { type: T }>;

/** Codes of a failed certificate check, as fetch reports them. */
const TLS_FAILURES: ReadonlySet<string> = new Set([
  "DEPTH_ZERO_SELF_SIGNED_CERT",
  "SELF_SIGNED_CERT_IN_CHAIN",
  "CERT_HAS_EXPIRED",
  "CERT_NOT_YET_VALID",
  "CERT_REVOKED",
  "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
  "UNABLE_TO_GET_ISSUER_CERT_LOCALLY",
  "HOSTNAME_MISMATCH",
]);

const failure = (reason: LinkErrorCode, message: string) =>
  new DaemonError(409, "command_refused", message, reason);

const loopback = new Set(["127.0.0.1", "localhost", "[::1]"]);
const Projects = z.array(z.object({ path: z.string(), lines: z.boolean().optional() }).loose());

/** The computer's side of the link: one outbound WebSocket to the server, calls in, forwards out. */
export class LinkClient {
  readonly #store: LinkStore;
  readonly #forwards = new Map<string, { done(frame: Frame<"result">): void }>();
  readonly #runtimes = new Map<string, RuntimeHandlers>();
  readonly #sessions = new Map<string, Set<string>>();
  #shared = new Set<string>();
  #status: ServerLinkState["status"] = "none";
  #error: string | null = null;
  #ws: WebSocket | undefined;
  #stop: AbortController | undefined;
  /** What the server listed last: its folders as `projects.list` answered them. */
  projects: Record<string, unknown>[] = [];

  constructor(private readonly options: LinkClientOptions) {
    this.#store = new LinkStore(options.profile);
    this.#shared = new Set(this.#store.saved?.shared);
  }

  state(): ServerLinkState {
    const saved = this.#store.saved;
    return {
      status: saved ? this.#status : "none",
      url: saved?.url ?? null,
      serverName: saved?.serverName ?? null,
      serverVersion: saved?.serverVersion ?? null,
      shared: [...this.#shared],
      error: this.#error,
    };
  }

  /** The folder of the server's Lines home; known from the first link on. */
  get home() {
    return this.#store.saved?.serverHome ?? undefined;
  }

  get linked() {
    return this.#store.saved !== undefined;
  }

  get online() {
    return this.#ws?.readyState === WebSocket.OPEN;
  }

  start() {
    if (this.#store.saved && !this.#stop) this.#run();
  }

  /** Exchanges the pairing code for a device secret and keeps the link up. */
  async connect(address: string, code: string) {
    if (this.#store.saved) throw new Error("This computer is already linked. Disconnect first.");
    const url = URL.parse(address);
    if (
      !url ||
      (url.protocol !== "https:" && !(url.protocol === "http:" && loopback.has(url.hostname)))
    )
      throw failure("bad_address", "Use the https address of the server.");
    const origin = url.origin;
    const response = await fetch(`${origin}/api/pair`, {
      method: "POST",
      headers: { "content-type": "application/json", origin },
      body: JSON.stringify({
        code,
        label: hostname().slice(0, 80) || "Computer",
        kind: "computer",
      }),
      signal: AbortSignal.timeout(CONNECT_TIMEOUT_MS),
    }).catch((error: unknown) => {
      const code = (error as { code?: unknown }).code;
      const tls =
        typeof code === "string" && (TLS_FAILURES.has(code) || code.startsWith("ERR_TLS"));
      throw failure(tls ? "tls" : "unreachable", "The server cannot be reached.");
    });
    if (!response.ok) {
      const problem = ProblemSchema.safeParse(await response.json().catch(() => undefined));
      // Anything that is not a Flecten problem answer comes from another or an older server.
      if (!problem.success) throw failure("version", "This is not a compatible Flecten server.");
      if (problem.data.code === "invalid_pairing")
        throw failure("bad_code", "The server did not accept the pairing code.");
      throw failure("refused", redact(problem.data.detail));
    }
    const value = response.headers
      .getSetCookie()
      .map((cookie) => cookie.split(";")[0] ?? "")
      .find((cookie) => cookie.startsWith(`${REMOTE_COOKIE}=`))
      ?.slice(REMOTE_COOKIE.length + 1);
    const dot = value?.indexOf(".") ?? -1;
    if (!value || dot < 1) throw failure("version", "The server sent no device secret.");
    await this.#store.save(
      {
        url: origin,
        deviceId: value.slice(0, dot),
        serverName: null,
        serverVersion: null,
        serverHome: null,
        shared: [],
      },
      value.slice(dot + 1),
    );
    this.#run();
    await this.#until((state) => state.status === "online" || state.status === "refused").catch(
      () => {
        throw failure("unreachable", "The server did not answer in time.");
      },
    );
    if (this.#status !== "online")
      throw failure("refused", this.#error ?? "The server refused the link.");
  }

  /** Closes the link when the daemon stops; the secret stays for the next start. */
  stop() {
    this.#halt();
  }

  /** Forgets the secret and asks the server to drop this device. */
  async disconnect() {
    const { saved, cookie } = this.#store;
    this.#halt();
    this.#store.forget();
    this.#shared.clear();
    this.#status = "none";
    this.#error = null;
    this.options.changed(this.state());
    if (!saved || !cookie) return;
    await fetch(`${saved.url}/api/devices/${encodeURIComponent(saved.deviceId)}`, {
      method: "DELETE",
      headers: { cookie: `${REMOTE_COOKIE}=${cookie}`, origin: saved.url },
      signal: AbortSignal.timeout(CONNECT_TIMEOUT_MS),
    }).catch(() => undefined);
  }

  /** Which of the saved local projects the server may reach. */
  async share(paths: string[]) {
    const known = new Map(
      readProjectIndex(this.options.profile)
        .projects.filter((project) => project.location === undefined)
        .map((project) => [project.path, project.name]),
    );
    for (const path of paths)
      if (!known.has(path)) throw new Error(`${path} is not a saved project.`);
    const saved = this.#store.saved;
    if (!saved) throw new Error("This computer is not linked.");
    this.#shared = new Set(paths);
    await this.#store.save({ ...saved, shared: paths });
    this.#send({ type: "shared", projects: this.#frameShared() });
    this.options.changed(this.state());
  }

  /** Runs a command at the server: `workspace` selects a folder, none means the Lines home. */
  forward(command: Record<string, unknown>, workspace?: string): Promise<unknown> {
    if (!this.online) return Promise.reject(new Error("The server is offline."));
    const id = crypto.randomUUID();
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#forwards.delete(id);
        reject(new Error("The server did not answer in time."));
      }, FORWARD_TIMEOUT_MS);
      this.#forwards.set(id, {
        done: (frame) => {
          clearTimeout(timer);
          if (frame.ok) resolve(frame.value);
          else reject(new Error(frame.error ?? "The server refused the command."));
        },
      });
      this.#send({
        type: "forward",
        id,
        command: { ...(workspace ? { workspace } : {}), command },
      });
    });
  }

  /** The runtime of a folder of the server: its commands travel the link and its events come back. */
  runtime(cwd: string, handlers: RuntimeHandlers): RuntimeProcess {
    if (!this.online) throw new Error("The server is offline.");
    this.#runtimes.set(cwd, handlers);
    return {
      pid: process.pid,
      send: (line) => void this.#command(cwd, handlers, line),
      stop: async () => {
        if (this.#runtimes.get(cwd) === handlers) this.#runtimes.delete(cwd);
        handlers.exit(0, null);
      },
    };
  }

  /** Every relayed message of a session the server started is the server's to see. */
  observe(workspace: ObservedWorkspace, message: Record<string, unknown>) {
    const ids = this.#sessions.get(workspace.cwd);
    if (!ids || !this.#shared.has(workspace.cwd)) return;
    const mine =
      typeof message.sessionId === "string"
        ? ids.has(message.sessionId)
        : message.type === "runtime.exhausted";
    if (mine) this.#send({ type: "event", project: workspace.cwd, message });
  }

  activity() {
    this.#send({ type: "activity", at: new Date().toISOString(), device: "desktop" });
  }

  #frameShared() {
    const names = new Map(
      readProjectIndex(this.options.profile).projects.map((p) => [p.path, p.name]),
    );
    return [...this.#shared].map((path) => ({ path, name: names.get(path) ?? path }));
  }

  #send(frame: LinkFrame) {
    if (this.online) this.#ws?.send(JSON.stringify(frame));
  }

  #halt() {
    this.#stop?.abort();
    this.#stop = undefined;
    this.#ws?.close(1000, "disconnect");
    this.#ws = undefined;
  }

  #until(done: (state: ServerLinkState) => boolean) {
    return new Promise<void>((resolve, reject) => {
      const timer = setTimeout(
        () => reject(new Error("The server did not answer in time.")),
        CONNECT_TIMEOUT_MS,
      );
      const check = () => {
        if (!done(this.state())) return setTimeout(check, 50);
        clearTimeout(timer);
        resolve();
      };
      check();
    });
  }

  #set(status: ServerLinkState["status"], error: string | null = null) {
    this.#status = status;
    this.#error = error;
    this.options.changed(this.state());
  }

  #run() {
    this.#halt();
    const stop = new AbortController();
    this.#stop = stop;
    void this.#loop(stop.signal);
  }

  async #loop(signal: AbortSignal) {
    let attempt = 0;
    while (!signal.aborted) {
      this.#set("connecting");
      const outcome = await this.#session(signal).catch((error: unknown) => {
        this.#set("offline", redact(error instanceof Error ? error.message : String(error)));
        return "failed" as const;
      });
      if (outcome === "refused" || signal.aborted) return;
      if (outcome === "closed") attempt = 0;
      this.#status = "offline";
      this.options.changed(this.state());
      const seconds = BACKOFF_SECONDS[Math.min(attempt, BACKOFF_SECONDS.length - 1)] ?? 30;
      await sleep(seconds * 1000, undefined, { signal }).catch(() => undefined);
      attempt += 1;
    }
  }

  async #session(signal: AbortSignal): Promise<"refused" | "closed" | "failed"> {
    const { saved, cookie } = this.#store;
    if (!saved || !cookie) return "refused";
    const headers = { cookie: `${REMOTE_COOKIE}=${cookie}`, origin: saved.url };
    const probe = await fetch(`${saved.url}/api/session`, {
      headers,
      signal: AbortSignal.any([signal, AbortSignal.timeout(CONNECT_TIMEOUT_MS)]),
    });
    if (probe.status === 401) {
      this.#set("refused", "The server removed this computer.");
      return "refused";
    }
    if (!probe.ok) throw new Error(`The server answered ${probe.status}.`);
    // Bun lets a client set the cookie and origin of the upgrade request.
    const Socket = WebSocket as unknown as new (
      url: string,
      options: { headers: Record<string, string> },
    ) => WebSocket & { terminate(): void };
    const ws = new Socket(`${saved.url.replace("http", "ws")}/api/link`, { headers });
    this.#ws = ws;
    const opened = await new Promise<boolean>((resolve) => {
      ws.addEventListener("open", () => resolve(true), { once: true });
      ws.addEventListener("close", () => resolve(false), { once: true });
      ws.addEventListener("error", () => resolve(false), { once: true });
    });
    if (!opened) return "failed";
    // A computer that slept or changed networks keeps a dead socket that never closes by itself.
    let answered = true;
    const ping = setInterval(() => {
      if (!answered) return ws.terminate();
      answered = false;
      this.#send({ type: "ping" });
    }, PING_MS);
    ws.addEventListener("message", (event) => {
      answered = true;
      void this.#receive(String(event.data));
    });
    this.#send({
      type: "hello",
      computerId: saved.deviceId,
      name: hostname(),
      version: this.options.version,
      shared: this.#frameShared(),
    });
    void this.#refresh();
    await new Promise<void>((resolve) =>
      ws.addEventListener("close", () => resolve(), { once: true }),
    );
    clearInterval(ping);
    this.#ws = undefined;
    for (const handlers of this.#runtimes.values()) handlers.exit(null, "link");
    this.#runtimes.clear();
    for (const forward of this.#forwards.values())
      forward.done({ type: "result", id: "", ok: false, error: "The server went offline." });
    this.#forwards.clear();
    return "closed";
  }

  /** What the person sees of the server: its name and folders. Failing here leaves the link up. */
  async #refresh() {
    const saved = this.#store.saved;
    if (!saved) return;
    try {
      const state = z
        .object({ name: z.string(), version: z.string() })
        .parse(await this.forward({ type: "server.state" }));
      const listed = z
        .object({ projects: Projects })
        .parse(await this.forward({ type: "projects.list" }));
      this.projects = listed.projects;
      const serverHome = listed.projects.find((project) => project.lines)?.path ?? null;
      await this.#store.save({
        ...saved,
        serverName: state.name,
        serverVersion: state.version,
        serverHome,
      });
      this.#set("online");
      this.options.online();
    } catch (error) {
      this.#set("online", redact(error instanceof Error ? error.message : String(error)));
    }
  }

  async #command(cwd: string, handlers: RuntimeHandlers, line: string) {
    const command = z.record(z.string(), z.unknown()).parse(JSON.parse(line));
    try {
      const value = await this.forward(command, cwd);
      handlers.line(JSON.stringify(value));
    } catch (error) {
      if (typeof command.requestId === "string")
        handlers.line(JSON.stringify(failedResponse(command.requestId, String(error))));
    }
  }

  async #receive(raw: string) {
    let json: unknown;
    try {
      json = JSON.parse(raw);
    } catch {
      return;
    }
    const parsed = LinkFrameSchema.safeParse(json);
    if (!parsed.success) return;
    const frame = parsed.data;
    switch (frame.type) {
      case "ping":
        return this.#send({ type: "pong" });
      case "result":
        return this.#forwards.get(frame.id)?.done(frame);
      case "push":
        return this.#runtimes
          .get(frame.workspace)
          ?.line(JSON.stringify(atServerSpace(frame.message)));
      case "call":
        return this.#call(frame);
      default:
        return;
    }
  }

  async #call(frame: Frame<"call">) {
    const answer = (value: Omit<Frame<"result">, "type" | "id">) => {
      this.#send({ type: "result", id: frame.id, ...value });
    };
    const type = frame.command.type;
    if (typeof type !== "string" || !callable.has(type) || !this.#shared.has(frame.project))
      return answer({ ok: false, error: "Not allowed" });
    try {
      const workspace = this.options.registry.open({ cwd: frame.project });
      const command = frame.command as { type: string; requestId?: string; sessionId?: string };
      if (type === "run" && command.sessionId) {
        const ids = this.#sessions.get(frame.project) ?? new Set<string>();
        ids.add(command.sessionId);
        this.#sessions.set(frame.project, ids);
      }
      const reply: unknown = JSON.parse(
        await workspace.request(command, commandTimeout(type, this.options.commandTimeoutMs)),
      );
      const failed = z
        .object({ ok: z.literal(false), error: z.string().optional() })
        .safeParse(reply);
      answer(
        failed.success
          ? { ok: false, error: failed.data.error ?? "Failed" }
          : { ok: true, value: reply },
      );
    } catch (error) {
      answer({ ok: false, error: redact(error instanceof Error ? error.message : String(error)) });
    }
  }
}
