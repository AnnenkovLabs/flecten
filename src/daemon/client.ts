import {
  DAEMON_PROTOCOL_VERSION,
  type DaemonRecord,
  readDaemonRecord,
} from "../../shared/daemon-protocol.cjs";
import { RemotePairingSchema, RemoteStateSchema } from "../../shared/remote";
import { isObject } from "../util/json";
import { DaemonError } from "./problem";
import {
  type DaemonHello,
  DaemonHelloSchema,
  ProblemSchema,
  type WorkspaceInfo,
  WorkspaceListSchema,
  WorkspaceReplySchema,
} from "./schema";

const PROBE_TIMEOUT_MS = 1_500;

export interface StreamEvent {
  /** Cursor of the event as `<epoch>-<n>`. */
  id?: string;
  /** One JSON document. */
  data: string;
}

/** Reads one server-sent event block; comments and fields other than id and data are skipped. */
function parseEvent(block: string): StreamEvent | null {
  let id: string | undefined;
  const data: string[] = [];
  for (const line of block.split("\n")) {
    if (line.startsWith("id: ")) id = line.slice(4);
    else if (line.startsWith("data: ")) data.push(line.slice(6));
  }
  if (data.length === 0) return null;
  return { data: data.join("\n"), ...(id === undefined ? {} : { id }) };
}

/** The HTTP side of the daemon API for command-line tools and tests. */
export class DaemonClient {
  readonly #url: string;
  readonly #token: string;

  constructor(record: Pick<DaemonRecord, "url" | "token">) {
    this.#url = record.url;
    this.#token = record.token;
  }

  async hello(signal?: AbortSignal): Promise<DaemonHello> {
    return DaemonHelloSchema.parse(await this.#json("GET", "/v1/hello", undefined, signal));
  }

  async workspaces(signal?: AbortSignal): Promise<WorkspaceInfo[]> {
    return WorkspaceListSchema.parse(await this.#json("GET", "/v1/workspaces", undefined, signal))
      .workspaces;
  }

  async open(cwd: string, projectless = false, signal?: AbortSignal): Promise<WorkspaceInfo> {
    const reply = await this.#json("POST", "/v1/workspaces", { cwd, projectless }, signal);
    return WorkspaceReplySchema.parse(reply).workspace;
  }

  async close(id: string): Promise<void> {
    await this.#json("DELETE", `/v1/workspaces/${id}`);
  }

  /** Sends one command and returns the `response` envelope of the runtime. */
  async send(
    id: string,
    command: Record<string, unknown>,
    signal?: AbortSignal,
  ): Promise<Record<string, unknown>> {
    const reply = await this.#json("POST", `/v1/workspaces/${id}/commands`, command, signal);
    if (!isObject(reply)) throw new DaemonError(502, "invalid_reply", "reply is not an object");
    return reply;
  }

  async remote(action: string, id?: string, signal?: AbortSignal) {
    const timeout = AbortSignal.timeout(60000);
    const stop = signal ? AbortSignal.any([signal, timeout]) : timeout;
    const path = "/v1/remote";
    if (action === "pair")
      return RemotePairingSchema.parse(
        await this.#json("POST", `${path}/pairings`, undefined, stop),
      );
    if (action === "revoke")
      return RemoteStateSchema.parse(
        await this.#json(
          "DELETE",
          `${path}/devices/${encodeURIComponent(id ?? "")}`,
          undefined,
          stop,
        ),
      );
    const patch =
      action === "enable" || action === "disable" ? { enabled: action === "enable" } : undefined;
    return RemoteStateSchema.parse(await this.#json(patch ? "PATCH" : "GET", path, patch, stop));
  }

  async remoteComputer(noCode: boolean, signal?: AbortSignal) {
    const timeout = AbortSignal.timeout(60_000);
    const stop = signal ? AbortSignal.any([signal, timeout]) : timeout;
    const path = "/v1/remote";
    let state = RemoteStateSchema.parse(await this.#json("GET", path, undefined, stop));
    if (!state.enabled) {
      state = RemoteStateSchema.parse(
        await this.#json(
          "PATCH",
          path,
          { enabled: true, lan: false, tailscale: false, cloudflare: { mode: "off" } },
          stop,
        ),
      );
    }
    const code = noCode
      ? null
      : RemotePairingSchema.parse(await this.#json("POST", `${path}/pairings`, undefined, stop))
          .code;
    return { port: state.port, code };
  }

  /** Any other authenticated request of the loopback API, for the paths `server` and `link`. */
  call(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<unknown> {
    return this.#json(method, path, body, signal);
  }

  async shutdown(): Promise<void> {
    await this.#json("POST", "/v1/shutdown", {});
  }

  /** Acceptance only. Discovery must confirm a new authenticated host before reporting success. */
  async restart(signal: AbortSignal = AbortSignal.timeout(5_000)): Promise<void> {
    await this.#json("POST", "/v1/restart", {}, signal);
  }

  /** The live events of a workspace, starting with `stream.hello`. Ends when the stream does. */
  async *events(
    id: string,
    options: { after?: string; signal?: AbortSignal } = {},
  ): AsyncGenerator<StreamEvent> {
    const response = await fetch(`${this.#url}/v1/workspaces/${id}/events`, {
      headers: {
        authorization: `Bearer ${this.#token}`,
        accept: "text/event-stream",
        ...(options.after === undefined ? {} : { "last-event-id": options.after }),
      },
      ...(options.signal === undefined ? {} : { signal: options.signal }),
    });
    if (!response.ok || response.body === null) throw await this.#failure(response);
    const decoder = new TextDecoder();
    let buffer = "";
    for await (const chunk of response.body) {
      buffer += decoder.decode(chunk, { stream: true });
      for (let end = buffer.indexOf("\n\n"); end >= 0; end = buffer.indexOf("\n\n")) {
        const event = parseEvent(buffer.slice(0, end));
        buffer = buffer.slice(end + 2);
        if (event !== null) yield event;
      }
    }
  }

  async #json(
    method: string,
    path: string,
    body?: unknown,
    signal?: AbortSignal,
  ): Promise<unknown> {
    const response = await fetch(`${this.#url}${path}`, {
      method,
      headers: {
        authorization: `Bearer ${this.#token}`,
        ...(body === undefined ? {} : { "content-type": "application/json" }),
      },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
      // The caller's signal is the deadline; Bun would cut a silent request after five minutes.
      ...(signal === undefined ? {} : { signal, timeout: false }),
    });
    if (!response.ok) throw await this.#failure(response);
    return response.json();
  }

  async #failure(response: Response): Promise<DaemonError> {
    const parsed = ProblemSchema.safeParse(await response.json().catch(() => undefined));
    if (parsed.success)
      return new DaemonError(
        response.status,
        parsed.data.code,
        parsed.data.detail,
        parsed.data.reason,
      );
    return new DaemonError(response.status, "http_error", `HTTP ${response.status}`);
  }
}

export interface LocatedDaemon {
  record: DaemonRecord;
  client: DaemonClient;
  hello: DaemonHello;
}

/**
 * The live daemon of a profile, or null when no record exists or nothing answers at its
 * address. A daemon that speaks another protocol version is an error, not an absence.
 */
export async function locateDaemon(profile: string): Promise<LocatedDaemon | null> {
  const record = readDaemonRecord(profile);
  if (record === null) return null;
  const client = new DaemonClient(record);
  let hello: DaemonHello;
  try {
    hello = await client.hello(AbortSignal.timeout(PROBE_TIMEOUT_MS));
  } catch {
    return null;
  }
  if (hello.protocolVersion !== DAEMON_PROTOCOL_VERSION) {
    throw new DaemonError(
      409,
      "protocol_mismatch",
      `flectend ${hello.version} speaks protocol ${hello.protocolVersion}, this client speaks ${DAEMON_PROTOCOL_VERSION}`,
    );
  }
  return { record, client, hello };
}
