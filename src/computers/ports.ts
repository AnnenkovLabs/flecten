import { connect, type Socket } from "node:net";
import { z } from "zod";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { allow, notFound } from "../daemon/http";
import { DaemonError, json, problem } from "../daemon/problem";
import type { Connection as DeviceStream } from "../daemon/remote/devices";
import { listening } from "./port-list";
import { type Pipe, pipe } from "./port-pipe";

/** Forwarded connections open at once on this computer. */
const MAX_CONNECTIONS = 256;
const CONNECT_MS = 10_000;
export const PortSchema = z.coerce.number().int().min(1).max(65535);

export interface PortSocketData {
  port: { tcp: Socket; pipe?: Pipe };
  deviceId: string;
  connection?: DeviceStream;
}
type PortSocket = Bun.ServerWebSocket<PortSocketData>;

let open = 0;

/** The loopback port of this daemon itself: its token gives everything, so it is never forwarded. */
function managementPort(profile: string): number {
  const url = readDaemonRecord(profile)?.url;
  return url ? Number(new URL(url).port) : 0;
}

function dial(port: number, host: string): Promise<Socket> {
  return new Promise((resolve, reject) => {
    const tcp = connect({ port, host, allowHalfOpen: true });
    const timer = setTimeout(() => tcp.destroy(new Error("timeout")), CONNECT_MS);
    const failed = (error: Error) => {
      clearTimeout(timer);
      reject(error);
    };
    tcp.once("error", failed);
    tcp.once("connect", () => {
      clearTimeout(timer);
      tcp.off("error", failed);
      // Until the pipe takes over, a reset must not end the daemon.
      tcp.on("error", () => undefined);
      tcp.pause();
      resolve(tcp);
    });
  });
}

/** `GET /api/computer/ports` and `/api/computer/ports/<port>` for a computer that added this one. */
export async function portsRoute(
  request: Request,
  server: Bun.Server<unknown>,
  target: string | undefined,
  context: { profile: string; own: number; deviceId: string; renew: string | undefined },
): Promise<Response | undefined> {
  allow(request, "GET");
  const management = managementPort(context.profile);
  if (target === undefined) {
    const ports = await listening();
    return json({ ports: ports.filter((p) => p.port !== management && p.port !== context.own) });
  }
  const port = PortSchema.safeParse(target);
  if (!port.success || port.data === management) throw notFound();
  if (open >= MAX_CONNECTIONS)
    throw new DaemonError(429, "command_refused", "Too many forwarded connections.");
  open += 1;
  let upgraded = false;
  try {
    const tcp = await dial(port.data, "127.0.0.1")
      .catch(() => dial(port.data, "::1"))
      .catch(() => {
        throw new DaemonError(502, "command_refused", "Nothing answers on this port.");
      });
    const data: PortSocketData = { port: { tcp }, deviceId: context.deviceId };
    upgraded = server.upgrade(request, {
      data,
      ...(context.renew ? { headers: { "set-cookie": context.renew } } : {}),
    });
    if (upgraded) return undefined;
    tcp.destroy();
    return problem(426, "upgrade_required", "this endpoint speaks WebSocket", {
      upgrade: "websocket",
    });
  } finally {
    if (!upgraded) open -= 1;
  }
}

export const portSockets = {
  open(ws: PortSocket) {
    ws.data.port.pipe = pipe(ws.data.port.tcp, {
      send: (data) => void ws.send(data),
      close: () => ws.close(1000),
    });
  },
  message(ws: PortSocket, raw: string | Buffer) {
    ws.data.port.pipe?.message(raw);
  },
  close(ws: PortSocket) {
    open -= 1;
    ws.data.connection?.detach();
    ws.data.port.pipe?.closed();
  },
};
