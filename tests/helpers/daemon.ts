import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  DAEMON_BEARER_SUBPROTOCOL_PREFIX,
  DAEMON_SUBPROTOCOL,
  type DaemonRecord,
} from "../../shared/daemon-protocol.cjs";
import { DaemonClient, type StreamEvent } from "../../src/daemon/client";
import { type Daemon, type DaemonOptions, startDaemon } from "../../src/daemon/daemon";
import type { WorkspaceInfo } from "../../src/daemon/schema";

/** The scripted runtime of tests/helpers/fake-runtime.ts as a daemon runtime command. */
export const FAKE_RUNTIME = [process.execPath, join(import.meta.dir, "fake-runtime.ts")] as const;

const daemons: Daemon[] = [];
const directories: string[] = [];
const sockets: WebSocket[] = [];

/** Bun's WebSocket takes request headers; the DOM type of the constructor does not say so. */
const HeaderSocket = WebSocket as unknown as new (
  url: string,
  options: { headers: Record<string, string> },
) => WebSocket;

export async function tempDirectory(prefix: string): Promise<string> {
  const directory = await mkdtemp(join(tmpdir(), prefix));
  directories.push(directory);
  return directory;
}

export interface TestDaemon {
  daemon: Daemon;
  client: DaemonClient;
  profile: string;
}

/** A daemon on a fresh profile whose workspaces run the scripted runtime. */
export async function testDaemon(options: Partial<DaemonOptions> = {}): Promise<TestDaemon> {
  const profile = options.profile ?? (await tempDirectory("flecten-daemon-profile-"));
  const daemon = await startDaemon({ runtime: FAKE_RUNTIME, graceMs: 150, ...options, profile });
  daemons.push(daemon);
  return { daemon, client: new DaemonClient(daemon.record), profile };
}

export async function cleanupDaemons(): Promise<void> {
  for (const socket of sockets.splice(0)) socket.close();
  for (const daemon of daemons.splice(0)) await daemon.stop();
  await Promise.all(
    directories.splice(0).map((directory) => rm(directory, { recursive: true, force: true })),
  );
}

/** Opens `cwd` and waits until its runtime reported status. */
export async function runningWorkspace(
  client: DaemonClient,
  cwd: string,
  projectless = false,
): Promise<WorkspaceInfo> {
  const { id } = await client.open(cwd, projectless);
  return waitForState(client, id, "running");
}

export async function waitForState(
  client: DaemonClient,
  id: string,
  state: WorkspaceInfo["state"],
): Promise<WorkspaceInfo> {
  let found: WorkspaceInfo | undefined;
  await waitFor(async () => {
    found = (await client.workspaces()).find((workspace) => workspace.id === id);
    return found?.state === state;
  });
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

/** Reads `count` server-sent events of a workspace and ends the stream. */
export async function readEvents(
  client: DaemonClient,
  workspaceId: string,
  count: number,
  after?: string,
): Promise<StreamEvent[]> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 5_000);
  const events: StreamEvent[] = [];
  try {
    const options = { signal: controller.signal, ...(after === undefined ? {} : { after }) };
    for await (const event of client.events(workspaceId, options)) {
      events.push(event);
      if (events.length >= count) break;
    }
  } finally {
    clearTimeout(timer);
    controller.abort();
  }
  return events;
}
