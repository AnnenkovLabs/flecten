import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { existsSync, rmSync } from "node:fs";
import { chmod, rm } from "node:fs/promises";
import { createServer, type Server, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { canonicalPath } from "../util/canonical-path";
import { isObject } from "../util/json";
import { redact } from "../util/redact";
import type { LockEndpoint } from "./project-lock";

export const BROKER_PROTOCOL_VERSION = 1;
export const MAX_IPC_LINE_BYTES = 4 * 1024 * 1024;
const AUTH_TIMEOUT_MS = 2_000;

const AuthMessageSchema = z.object({
  type: z.literal("attach.auth"),
  secret: z.string().min(1),
  protocolVersion: z.number().int().positive(),
});

export interface BrokerClient {
  readonly id: string;
  send(message: unknown): void;
  close(): void;
}

export interface SidecarBroker {
  readonly endpoint: LockEndpoint;
  broadcast(message: unknown): void;
  clientCount(): number;
  cleanupSync(): void;
  close(): Promise<void>;
}

export interface BrokerOptions {
  cwd: string;
  onAttach(client: BrokerClient): void;
  onLine(line: string, client: BrokerClient): void;
}

function serialize(message: unknown): string {
  const safe =
    isObject(message) && message.type === "error" && typeof message.message === "string"
      ? { ...message, message: redact(message.message) }
      : message;
  return `${JSON.stringify(safe)}\n`;
}

function safeSecretEqual(candidate: string, expected: string): boolean {
  const a = Buffer.from(candidate, "utf8");
  const b = Buffer.from(expected, "utf8");
  return a.length === b.length && timingSafeEqual(a, b);
}

/**
 * Picks a short local IPC address so Unix domain sockets never hit the 104-byte sun_path cap.
 * Windows uses a named pipe; POSIX uses a 0o600 socket in XDG_RUNTIME_DIR, tmpdir, or /tmp.
 */
function socketAddress(cwd: string): string {
  const hash = createHash("sha256").update(canonicalPath(cwd)).digest("hex").slice(0, 16);
  const suffix = randomBytes(6).toString("hex");
  const name = `flecten-${hash}-${suffix}`;
  if (process.platform === "win32") return `\\\\.\\pipe\\${name}`;
  const runtimeDir = process.env.XDG_RUNTIME_DIR;
  if (runtimeDir && runtimeDir.length <= 48 && existsSync(runtimeDir)) {
    return join(runtimeDir, `${name}.sock`);
  }
  const dir = tmpdir();
  if (dir.length <= 50) return join(dir, `${name}.sock`);
  return join("/tmp", `${name}.sock`);
}

function writeSocket(socket: Socket, payload: string): void {
  if (!socket.destroyed && socket.writable) {
    socket.write(payload);
  }
}

export async function startSidecarBroker(options: BrokerOptions): Promise<SidecarBroker> {
  const address = socketAddress(options.cwd);
  const secret = randomBytes(32).toString("hex");
  const clients = new Map<BrokerClient, Socket>();
  const sockets = new Set<Socket>();
  let closed = false;

  const server: Server = createServer((socket) => {
    if (closed) {
      socket.destroy();
      return;
    }
    sockets.add(socket);
    socket.setEncoding("utf8");
    const clientId = randomBytes(8).toString("hex");
    let authenticated = false;
    let buffer = "";
    let client: BrokerClient | null = null;

    const authTimer = setTimeout(() => {
      if (!authenticated) {
        writeSocket(socket, serialize({ type: "attach.error", message: "auth timeout" }));
        socket.destroy();
      }
    }, AUTH_TIMEOUT_MS);

    const detach = (): void => {
      clearTimeout(authTimer);
      sockets.delete(socket);
      if (client) {
        clients.delete(client);
        client = null;
      }
    };

    const handleLine = (line: string): void => {
      if (!authenticated) {
        clearTimeout(authTimer);
        let parsed: unknown;
        try {
          parsed = JSON.parse(line);
        } catch {
          writeSocket(socket, serialize({ type: "attach.error", message: "invalid auth JSON" }));
          socket.end();
          return;
        }
        const auth = AuthMessageSchema.safeParse(parsed);
        if (
          !auth.success ||
          auth.data.protocolVersion !== BROKER_PROTOCOL_VERSION ||
          !safeSecretEqual(auth.data.secret, secret)
        ) {
          writeSocket(socket, serialize({ type: "attach.error", message: "unauthorized" }));
          socket.end();
          return;
        }
        authenticated = true;
        client = {
          id: clientId,
          send: (message) => writeSocket(socket, serialize(message)),
          close: () => socket.end(),
        };
        clients.set(client, socket);
        writeSocket(
          socket,
          serialize({ type: "attach.ok", protocolVersion: BROKER_PROTOCOL_VERSION }),
        );
        options.onAttach(client);
        return;
      }
      if (client && line.trim().length > 0) {
        options.onLine(line, client);
      }
    };

    socket.on("data", (chunk: string) => {
      buffer += chunk;
      if (Buffer.byteLength(buffer, "utf8") > MAX_IPC_LINE_BYTES && !buffer.includes("\n")) {
        if (authenticated) {
          writeSocket(
            socket,
            serialize({ type: "error", code: "invalid_input", message: "command exceeds 4 MiB" }),
          );
        }
        socket.destroy();
        return;
      }
      for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
        const raw = buffer.slice(0, end);
        const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
        buffer = buffer.slice(end + 1);
        if (Buffer.byteLength(line, "utf8") > MAX_IPC_LINE_BYTES) {
          if (authenticated) {
            writeSocket(
              socket,
              serialize({ type: "error", code: "invalid_input", message: "command exceeds 4 MiB" }),
            );
          }
          socket.destroy();
          return;
        }
        handleLine(line);
        if (socket.destroyed) return;
      }
    });

    socket.on("close", detach);
    socket.on("error", detach);
  });

  await new Promise<void>((resolve, reject) => {
    const onError = (error: Error): void => {
      server.removeListener("listening", onListening);
      reject(error);
    };
    const onListening = (): void => {
      server.removeListener("error", onError);
      resolve();
    };
    server.once("error", onError);
    server.once("listening", onListening);
    server.listen(address);
  });

  if (process.platform !== "win32") {
    await chmod(address, 0o600).catch(() => undefined);
  }

  const cleanupSync = (): void => {
    if (process.platform === "win32") return;
    try {
      rmSync(address, { force: true });
    } catch {
      // Socket file already removed.
    }
  };

  return {
    endpoint: { socket: address, secret, protocolVersion: BROKER_PROTOCOL_VERSION },
    broadcast(message: unknown): void {
      if (clients.size === 0) return;
      const payload = serialize(message);
      for (const socket of clients.values()) {
        writeSocket(socket, payload);
      }
    },
    clientCount: () => clients.size,
    cleanupSync,
    async close(): Promise<void> {
      if (closed) return;
      closed = true;
      for (const socket of sockets) socket.destroy();
      sockets.clear();
      clients.clear();
      await new Promise<void>((resolve) => server.close(() => resolve()));
      if (process.platform !== "win32") {
        await rm(address, { force: true }).catch(() => undefined);
      }
    },
  };
}
