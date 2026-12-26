// How tests talk to a daemon: its authenticated API, the sockets of its workspaces, its folders.
import { mkdtemp } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  DAEMON_BEARER_SUBPROTOCOL_PREFIX,
  DAEMON_SUBPROTOCOL,
  type DaemonRecord,
} from "../../shared/daemon-protocol.cjs";
import { removeFolder } from "./remove-folder";

const directories: string[] = [];
const sockets: WebSocket[] = [];

export async function tempDirectory(prefix: string): Promise<string> {
  const directory = await mkdtemp(join(tmpdir(), prefix));
  directories.push(directory);
  return directory;
}

export function closeSockets(): void {
  for (const socket of sockets.splice(0)) socket.close();
}

export async function removeDirectories(): Promise<void> {
  await Promise.all(directories.splice(0).map(removeFolder));
}

export interface HostWorkspace {
  id: string;
  cwd: string;
  state: "starting" | "running" | "stopping" | "stopped";
  pid: number | null;
  clients: number;
  [field: string]: unknown;
}

/** The authenticated API of a running daemon. */
export class HostClient {
  constructor(readonly record: DaemonRecord) {}

  async call(method: string, path: string, body?: unknown): Promise<Record<string, unknown>> {
    const response = await fetch(`${this.record.url}${path}`, {
      method,
      headers: {
        authorization: `Bearer ${this.record.token}`,
        ...(body === undefined ? {} : { "content-type": "application/json" }),
      },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
      signal: AbortSignal.timeout(60_000),
    });
    const reply = (await response.json()) as Record<string, unknown>;
    if (!response.ok)
      throw Object.assign(new Error(String(reply.detail)), { code: reply.code, reply });
    return reply;
  }

  async workspaces(): Promise<HostWorkspace[]> {
    return (await this.call("GET", "/v1/workspaces")).workspaces as HostWorkspace[];
  }

  async open(cwd: string, projectless = false): Promise<HostWorkspace> {
    const reply = await this.call("POST", "/v1/workspaces", { cwd, projectless });
    return reply.workspace as HostWorkspace;
  }

  send(id: string, command: Record<string, unknown>): Promise<Record<string, unknown>> {
    return this.call("POST", `/v1/workspaces/${id}/commands`, command);
  }
}

interface Listed {
  id: string;
  state: string;
}
interface Workspaces<W extends Listed> {
  workspaces(): Promise<W[]>;
  open(cwd: string, projectless?: boolean): Promise<W>;
}

/** Opens `cwd` and waits until its runtime reported status. */
export async function runningWorkspace<W extends Listed>(
  client: Workspaces<W>,
  cwd: string,
  projectless = false,
): Promise<W> {
  const { id } = await client.open(cwd, projectless);
  // A busy Windows machine needs more than the usual five seconds to start a runtime.
  return waitForState(client, id, "running", 20_000);
}

export async function waitForState<W extends Listed>(
  client: Pick<Workspaces<W>, "workspaces">,
  id: string,
  state: string,
  timeoutMs?: number,
): Promise<W> {
  let found: W | undefined;
  await waitFor(async () => {
    found = (await client.workspaces()).find((workspace) => workspace.id === id);
    return found?.state === state;
  }, timeoutMs);
  if (found === undefined) throw new Error("workspace disappeared");
  return found;
}

export async function waitFor(check: () => boolean | Promise<boolean>, timeoutMs = 5_000) {
  const deadline = Date.now() + timeoutMs;
  while (!(await check())) {
    if (Date.now() >= deadline) throw new Error("condition was not met in time");
    await Bun.sleep(15);
  }
}

/** Bun's WebSocket takes request headers; the DOM type of the constructor does not say so. */
const HeaderSocket = WebSocket as unknown as new (
  url: string,
  options: { headers: Record<string, string> },
) => WebSocket;

export interface Frame {
  cursor?: number;
  message: Record<string, unknown>;
}

export interface TestSocket {
  /** Every frame after `stream.hello`, in arrival order. */
  frames: Frame[];
  hello: Record<string, unknown>;
  /** The subprotocol the daemon agreed to. */
  protocol: string;
  next(match: (frame: Frame) => boolean, timeoutMs?: number): Promise<Frame>;
  send(command: Record<string, unknown>): void;
  sendRaw(text: string): void;
  /** Closes with `code` and resolves with the code the other side observed. */
  close(code?: number): Promise<number>;
  closed: Promise<number>;
}

export interface SocketOptions {
  client?: string;
  after?: string;
  token?: string;
  auth?: "subprotocol" | "header";
}

/** Opens a workspace socket and resolves once the daemon said `stream.hello`. */
export function openSocket(
  record: DaemonRecord,
  workspaceId: string,
  options: SocketOptions = {},
): Promise<TestSocket> {
  const url = new URL(`/v1/workspaces/${workspaceId}/socket`, record.url);
  url.protocol = "ws:";
  if (options.client !== undefined) url.searchParams.set("client", options.client);
  if (options.after !== undefined) url.searchParams.set("after", options.after);
  const token = options.token ?? record.token;
  const ws =
    options.auth === "header"
      ? new HeaderSocket(url.href, { headers: { authorization: `Bearer ${token}` } })
      : new WebSocket(url.href, [
          DAEMON_SUBPROTOCOL,
          `${DAEMON_BEARER_SUBPROTOCOL_PREFIX}${token}`,
        ]);
  sockets.push(ws);
  const frames: Frame[] = [];
  const waiters = new Set<() => void>();
  let resolveClosed: (code: number) => void = () => undefined;
  const closed = new Promise<number>((done) => {
    resolveClosed = done;
  });
  return new Promise<TestSocket>((resolve, reject) => {
    let hello: Record<string, unknown> | undefined;
    ws.onmessage = (event) => {
      const frame = JSON.parse(String(event.data)) as Frame;
      if (hello === undefined && frame.message.type === "stream.hello") {
        hello = frame.message;
        resolve({
          frames,
          hello,
          protocol: ws.protocol,
          closed,
          async next(match, timeoutMs = 5_000) {
            const deadline = Date.now() + timeoutMs;
            for (;;) {
              const found = frames.find(match);
              if (found !== undefined) return found;
              const left = deadline - Date.now();
              if (left <= 0) throw new Error("frame did not arrive in time");
              await new Promise<void>((wake) => {
                const timer = setTimeout(wake, left);
                waiters.add(() => {
                  clearTimeout(timer);
                  wake();
                });
              });
            }
          },
          send: (command) => ws.send(JSON.stringify({ command })),
          sendRaw: (text) => ws.send(text),
          close(code = 1000) {
            ws.close(code);
            return closed;
          },
        });
        return;
      }
      frames.push(frame);
      for (const wake of [...waiters]) {
        waiters.delete(wake);
        wake();
      }
    };
    ws.onclose = (event) => {
      resolveClosed(event.code);
      if (hello === undefined) reject(new Error(`socket closed before hello (${event.code})`));
    };
  });
}
