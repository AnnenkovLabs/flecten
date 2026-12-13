import { createConnection, type Socket } from "node:net";
import { StringDecoder } from "node:string_decoder";
import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import { ProjectLockedError } from "../errors";
import { isObject } from "../util/json";
import {
  LOCK_WAIT_MS,
  type LockHolder,
  lockProject,
  type ProjectLock,
  readProjectLock,
} from "./project-lock";
import { BROKER_PROTOCOL_VERSION, MAX_IPC_LINE_BYTES } from "./sidecar-broker";

const ATTACH_TIMEOUT_MS = 1_500;
const POLL_MS = 100;

const HandshakeSchema = z.discriminatedUnion("type", [
  z.object({ type: z.literal("attach.ok"), protocolVersion: z.number().int().positive() }),
  z.object({ type: z.literal("attach.error"), message: z.string() }),
]);

export interface AttachedBroker {
  sendLine(line: string): boolean;
  onLine(listener: (line: string) => void): void;
  readonly closed: Promise<void>;
  close(): void;
}

export type AcquireResult =
  | { mode: "primary"; lock: ProjectLock }
  | { mode: "attached"; broker: AttachedBroker; holderPid: number };

export interface BoundedLineReader {
  close(): void;
}

/** Reads UTF-8 lines with a hard per-line byte ceiling so un-newlined payloads cannot OOM. */
export function createBoundedLineReader(
  input: NodeJS.ReadableStream,
  options: {
    maxBytes?: number;
    onLine(line: string): void;
    onOversize(): void;
    onClose(): void;
  },
): BoundedLineReader {
  const maxBytes = options.maxBytes ?? MAX_IPC_LINE_BYTES;
  // A character of several bytes may arrive split across two chunks: decode it whole.
  const decoder = new StringDecoder("utf8");
  let buffer = "";
  let oversize = false;
  let closed = false;

  const finish = (): void => {
    if (closed) return;
    closed = true;
    input.removeListener("data", onData);
    input.removeListener("end", onEnd);
    input.removeListener("close", onEnd);
    options.onClose();
  };

  const onData = (chunk: string | Buffer): void => {
    if (closed) return;
    const text = typeof chunk === "string" ? chunk : decoder.write(chunk);
    buffer += text;

    while (buffer.length > 0 && !closed) {
      const nl = buffer.indexOf("\n");
      if (oversize) {
        if (nl < 0) {
          buffer = "";
          return;
        }
        buffer = buffer.slice(nl + 1);
        oversize = false;
        continue;
      }
      if (nl < 0) {
        if (Buffer.byteLength(buffer, "utf8") > maxBytes) {
          buffer = "";
          oversize = true;
          options.onOversize();
        }
        return;
      }
      const raw = buffer.slice(0, nl);
      const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
      buffer = buffer.slice(nl + 1);
      if (Buffer.byteLength(line, "utf8") > maxBytes) {
        options.onOversize();
        continue;
      }
      options.onLine(line);
    }
  };

  const onEnd = (): void => {
    if (!closed && !oversize && buffer.length > 0) {
      const line = buffer.endsWith("\r") ? buffer.slice(0, -1) : buffer;
      buffer = "";
      if (Buffer.byteLength(line, "utf8") > maxBytes) options.onOversize();
      else options.onLine(line);
    }
    finish();
  };

  input.on("data", onData);
  input.once("end", onEnd);
  input.once("close", onEnd);

  return {
    close(): void {
      if (closed) return;
      closed = true;
      input.removeListener("data", onData);
      input.removeListener("end", onEnd);
      input.removeListener("close", onEnd);
      if ("pause" in input && typeof input.pause === "function") input.pause();
    },
  };
}

function parseJsonObject(line: string): Record<string, unknown> | null {
  try {
    const parsed: unknown = JSON.parse(line);
    return isObject(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

export interface AttachedForwarder {
  send(line: string): void;
  rejectPending(reason: string): void;
  pendingCount(): number;
}

/**
 * Tracks forwarded requestIds for a secondary sidecar and immediately emits structured error
 * replies if the primary broker disconnects or refuses a write.
 */
export function createAttachedForwarder(
  attached: AttachedBroker,
  options: {
    writeLine(line: string): void;
    onRequestError(requestId: string | undefined, message: string): void;
    maxBytes?: number;
  },
): AttachedForwarder {
  const maxBytes = options.maxBytes ?? MAX_IPC_LINE_BYTES;
  const pending = new Set<string>();

  const rejectPending = (reason: string): void => {
    if (pending.size === 0) return;
    const ids = [...pending];
    pending.clear();
    for (const id of ids) options.onRequestError(id, reason);
  };

  attached.onLine((line) => {
    const parsed = parseJsonObject(line);
    if (parsed && parsed.type === "response" && typeof parsed.requestId === "string") {
      pending.delete(parsed.requestId);
    }
    options.writeLine(line);
  });

  void attached.closed.then(() => {
    rejectPending("Primary sidecar disconnected before completing the request");
  });

  return {
    send(line: string): void {
      const parsed = parseJsonObject(line);
      const requestId =
        parsed && typeof parsed.requestId === "string" ? parsed.requestId : undefined;
      if (Buffer.byteLength(line, "utf8") > maxBytes) {
        options.onRequestError(requestId, "command exceeds 4 MiB");
        return;
      }
      if (requestId !== undefined) pending.add(requestId);
      if (!attached.sendLine(line)) {
        if (requestId !== undefined) pending.delete(requestId);
        options.onRequestError(
          requestId,
          "Primary sidecar disconnected before receiving the request",
        );
      }
    },
    rejectPending,
    pendingCount: () => pending.size,
  };
}

export async function connectToBroker(
  holder: LockHolder,
  timeoutMs = ATTACH_TIMEOUT_MS,
): Promise<AttachedBroker | null> {
  if (!holder.socket || !holder.secret || holder.protocolVersion !== BROKER_PROTOCOL_VERSION) {
    return null;
  }
  const address = holder.socket;
  const secret = holder.secret;

  return new Promise<AttachedBroker | null>((resolve) => {
    const socket: Socket = createConnection(address);
    socket.setEncoding("utf8");
    let settled = false;
    let authenticated = false;
    let buffer = "";
    const pendingLines: string[] = [];
    let listener: ((line: string) => void) | null = null;
    let resolveClosed!: () => void;
    const closed = new Promise<void>((done) => {
      resolveClosed = done;
    });

    const fail = (): void => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      socket.destroy();
      resolveClosed();
      resolve(null);
    };

    const abortOversize = (): void => {
      buffer = "";
      socket.destroy();
      if (!settled) fail();
      else resolveClosed();
    };

    const timer = setTimeout(fail, timeoutMs);

    const deliver = (line: string): void => {
      if (listener) listener(line);
      else pendingLines.push(line);
    };

    socket.once("connect", () => {
      socket.write(
        `${JSON.stringify({
          type: "attach.auth",
          secret,
          protocolVersion: BROKER_PROTOCOL_VERSION,
        })}\n`,
      );
    });

    socket.on("data", (chunk: string) => {
      buffer += chunk;
      if (Buffer.byteLength(buffer, "utf8") > MAX_IPC_LINE_BYTES && !buffer.includes("\n")) {
        abortOversize();
        return;
      }
      for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
        const raw = buffer.slice(0, end);
        const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
        buffer = buffer.slice(end + 1);
        if (Buffer.byteLength(line, "utf8") > MAX_IPC_LINE_BYTES) {
          abortOversize();
          return;
        }
        if (!line.trim()) continue;
        if (!authenticated) {
          let parsed: unknown;
          try {
            parsed = JSON.parse(line);
          } catch {
            fail();
            return;
          }
          const handshake = HandshakeSchema.safeParse(parsed);
          if (!handshake.success || handshake.data.type !== "attach.ok") {
            fail();
            return;
          }
          authenticated = true;
          settled = true;
          clearTimeout(timer);
          resolve({
            sendLine(outbound: string): boolean {
              if (
                socket.destroyed ||
                !socket.writable ||
                Buffer.byteLength(outbound, "utf8") > MAX_IPC_LINE_BYTES
              ) {
                return false;
              }
              socket.write(`${outbound}\n`);
              return true;
            },
            onLine(next: (inbound: string) => void): void {
              listener = next;
              for (const queued of pendingLines.splice(0)) next(queued);
            },
            closed,
            close(): void {
              socket.end();
            },
          });
          continue;
        }
        deliver(line);
      }
    });

    socket.on("error", () => {
      if (!settled) fail();
      else resolveClosed();
    });

    socket.on("close", () => {
      if (!settled) fail();
      else resolveClosed();
    });
  });
}

/**
 * Acquires the project lock to boot as primary, or attaches to an existing live broker for
 * the same workspace. Throws `ProjectLockedError` only if a live non-attachable holder keeps
 * the lock for the full wait window.
 */
export async function acquireOrAttach(cwd: string, waitMs = LOCK_WAIT_MS): Promise<AcquireResult> {
  const deadline = Date.now() + waitMs;
  for (;;) {
    try {
      const lock = await lockProject(cwd, 0);
      return { mode: "primary", lock };
    } catch (error) {
      if (!(error instanceof ProjectLockedError)) throw error;
      const holder = await readProjectLock(cwd);
      if (holder) {
        const broker = await connectToBroker(holder);
        if (broker) {
          return { mode: "attached", broker, holderPid: holder.pid };
        }
      }
      if (Date.now() >= deadline) throw error;
      await sleep(POLL_MS);
    }
  }
}
