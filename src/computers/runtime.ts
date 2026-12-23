import { randomUUID } from "node:crypto";
import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import { formatCursor } from "../../shared/daemon-protocol.cjs";
import { REMOTE_UPLOAD_MAX_BYTES } from "../../shared/remote";
import { allow } from "../daemon/http";
import { DaemonError } from "../daemon/problem";
import type { RuntimeHandlers, RuntimeProcess } from "../daemon/runtime-process";
import { ProblemSchema, WorkspaceReplySchema } from "../daemon/schema";
import { computerFolder, failedResponse } from "../daemon/wire";
import type { Connection } from "./connection";
import type { PeerSocket } from "./heartbeat";
import { PEER_TIMEOUT_MS } from "./pairing";

const RETRY_MS = [500, 1_000, 2_000, 5_000] as const;
const QUEUE_MS = 15_000;
const PROXY_MS = 10 * 60_000;
/** Unlike 1000, this close code leaves an agent at work there; an idle runtime stops by itself. */
const LEFT = 4000;
/** What the peer's daemon says about itself and its own connections stays on the peer. */
const PEER_ONLY: ReadonlySet<string> = new Set([
  "stream.hello",
  "stream.error",
  "link.changed",
  "flamewake.changed",
  "flamewake.tell",
  "computers.changed",
  "computers.step",
]);
const Frame = z.object({
  cursor: z.number().int().nonnegative().optional(),
  message: z.looseObject({
    type: z.string(),
    resumed: z.boolean().optional(),
    requestId: z.string().optional(),
  }),
});
const Command = z.looseObject({ requestId: z.string().optional() });

export interface ComputerRuntime extends RuntimeProcess {
  /** Id of the workspace on the other computer, once it was opened there. */
  peerId(): string | undefined;
}

/** Opens the folder on the other computer, or returns the workspace that already serves it. */
export async function openPeer(
  connection: Connection,
  cwd: string,
  projectless: boolean,
  signal: AbortSignal,
) {
  const response = await connection.call("POST", "/api/workspaces", {
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ cwd, projectless }),
    signal: AbortSignal.any([signal, AbortSignal.timeout(PEER_TIMEOUT_MS)]),
  });
  if ([403, 404, 422].includes(response.status)) {
    const problem = ProblemSchema.safeParse(await response.json().catch(() => undefined));
    throw new DaemonError(
      422,
      "invalid_workspace",
      problem.success ? problem.data.detail : "The computer cannot open this folder.",
    );
  }
  if (!response.ok) throw new Error(`The computer answered ${response.status}.`);
  return WorkspaceReplySchema.parse(await response.json()).workspace;
}

/** Forwards an upload or a protocol request of a folder to the computer it lives on. */
export async function proxyPeer(
  connection: Connection,
  folder: { cwd: string; projectless: boolean; peer: string | undefined },
  request: Request,
  rest: string,
  stop: AbortSignal,
) {
  const upload = rest === "uploads";
  allow(request, upload ? "POST" : "GET");
  if (Number(request.headers.get("content-length")) > REMOTE_UPLOAD_MAX_BYTES)
    throw new DaemonError(413, "too_large", "upload exceeds 25 MiB");
  const signal = AbortSignal.any([request.signal, stop, AbortSignal.timeout(PROXY_MS)]);
  const id = folder.peer ?? (await openPeer(connection, folder.cwd, folder.projectless, signal)).id;
  const headers: Record<string, string> = {};
  for (const name of ["content-type", "x-file-name", "range"]) {
    const value = request.headers.get(name);
    if (value !== null) headers[name] = value;
  }
  const response = await connection.call(
    request.method,
    `/api/workspaces/${id}/${rest}${new URL(request.url).search}`,
    { headers, signal, ...(upload ? { body: request.body } : {}) },
  );
  const answer = new Headers();
  for (const name of ["content-type", "content-length", "content-range", "accept-ranges"]) {
    const value = response.headers.get(name);
    if (value !== null) answer.set(name, value);
  }
  return new Response(response.body, { status: response.status, headers: answer });
}

/**
 * The runtime of a folder on another computer: commands travel a workspace socket there and its
 * events come back. A lost socket resumes from the last cursor, so nothing is lost or repeated.
 */
export function computerRuntime(
  connection: Connection,
  cwd: string,
  projectless: boolean,
  handlers: RuntimeHandlers,
): ComputerRuntime {
  const stop = new AbortController();
  const client = `pc-${randomUUID()}`;
  const queue: { line: string; timer: ReturnType<typeof setTimeout> }[] = [];
  let socket: PeerSocket | undefined;
  /** Commands without an answer yet, by request id. */
  const sent = new Map<string, string>();
  /** The request whose answer proves that everything missed has arrived. */
  let settling: string | undefined;
  /** True once the current socket has caught up: commands may go straight through. */
  let live = false;
  let greeted = false;
  let peer: string | undefined;
  let after: { epoch: string; cursor: number } | undefined;
  const unsubscribe = connection.onDown(() => socket?.terminate());

  const write = (line: string) => {
    const { requestId } = Command.parse(JSON.parse(line));
    if (requestId !== undefined) sent.set(requestId, line);
    socket?.send(`{"command":${line}}`);
  };
  const flow = () => {
    live = true;
    for (const entry of queue.splice(0)) {
      clearTimeout(entry.timer);
      write(entry.line);
    }
  };
  const finish = (code: number | null, signal: string | null) => {
    if (stop.signal.aborted) return;
    stop.abort();
    unsubscribe();
    for (const entry of queue.splice(0)) clearTimeout(entry.timer);
    socket?.close(LEFT);
    handlers.exit(code, signal);
  };

  const receive = (data: string) => {
    let json: unknown;
    try {
      json = JSON.parse(data);
    } catch {
      return;
    }
    const frame = Frame.safeParse(json);
    if (!frame.success || stop.signal.aborted) return;
    const { cursor, message } = frame.data;
    if (message.type === "stream.hello") {
      // What was missed is gone, so a new runtime has to load the state again.
      if (message.resumed !== true) return finish(null, "link");
      if (!greeted) write(JSON.stringify({ type: "hello" }));
      greeted = true;
      if (!sent.size) return flow();
      // Answers given meanwhile come first; what is still open after them may never have arrived.
      settling = randomUUID();
      socket?.send(JSON.stringify({ command: { type: "computers.list", requestId: settling } }));
      return;
    }
    if (cursor !== undefined && after) after.cursor = cursor;
    if (PEER_ONLY.has(message.type)) return;
    if (message.type === "response" && message.requestId !== undefined) {
      if (message.requestId === settling) {
        for (const line of sent.values()) socket?.send(`{"command":${line},"again":true}`);
        return flow();
      }
      sent.delete(message.requestId);
    }
    if (message.type === "status") message.location = connection.saved.id;
    handlers.line(JSON.stringify(message));
  };

  /** One socket from open to close; true when it got as far as `stream.hello`. */
  const stream = (path: string) =>
    new Promise<boolean>((resolve) => {
      const ws = connection.socket(path);
      socket = ws;
      let reached = false;
      const opening = setTimeout(() => ws.terminate(), PEER_TIMEOUT_MS);
      ws.addEventListener("open", () => clearTimeout(opening), { once: true });
      ws.addEventListener("message", (event) => {
        receive(String(event.data));
        reached ||= live;
      });
      ws.addEventListener(
        "close",
        () => {
          clearTimeout(opening);
          socket = undefined;
          live = false;
          resolve(reached);
        },
        { once: true },
      );
    });

  const run = async () => {
    let attempt = 0;
    while (!stop.signal.aborted) {
      let way = connection.generation;
      try {
        await connection.whenOnline(stop.signal);
        way = connection.generation;
        const info = await openPeer(connection, cwd, projectless, stop.signal);
        peer = info.id;
        after ??= {
          epoch: connection.peerEpoch,
          cursor: info.state === "starting" ? info.bootCursor : info.cursor,
        };
        if (stop.signal.aborted) return;
        const path = `/api/workspaces/${peer}/socket?client=${client}&after=${formatCursor(after.epoch, after.cursor)}`;
        if (await stream(path)) attempt = 0;
      } catch (error) {
        if (stop.signal.aborted) return;
        if (error instanceof DaemonError && error.code === "invalid_workspace") {
          handlers.line(JSON.stringify(computerFolder(error.message)));
          return finish(null, null);
        }
      }
      // The computer moved to a better way: go there at once.
      if (connection.generation !== way) {
        attempt = 0;
        continue;
      }
      const delay = RETRY_MS[Math.min(attempt, RETRY_MS.length - 1)] ?? 5_000;
      attempt += 1;
      await sleep(delay, undefined, { signal: stop.signal }).catch(() => undefined);
    }
  };
  void run();

  return {
    pid: process.pid,
    peerId: () => peer,
    send(line) {
      if (live && socket?.readyState === WebSocket.OPEN) return void write(line);
      const entry = {
        line,
        timer: setTimeout(() => {
          queue.splice(queue.indexOf(entry), 1);
          const { requestId } = Command.parse(JSON.parse(line));
          if (requestId !== undefined)
            handlers.line(JSON.stringify(failedResponse(requestId, "The computer is offline.")));
        }, QUEUE_MS),
      };
      queue.push(entry);
    },
    async stop() {
      // The workspace marks itself as stopping only after this call returns its promise.
      await Promise.resolve();
      finish(0, null);
    },
  };
}
