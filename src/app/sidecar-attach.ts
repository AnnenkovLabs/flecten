import { createConnection, type Socket } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import { ProjectLockedError } from "../errors";
import {
  LOCK_WAIT_MS,
  type LockHolder,
  lockProject,
  type ProjectLock,
  readProjectLock,
} from "./project-lock";
import { BROKER_PROTOCOL_VERSION } from "./sidecar-broker";

const ATTACH_TIMEOUT_MS = 1_500;
const POLL_MS = 100;

const HandshakeSchema = z.discriminatedUnion("type", [
  z.object({ type: z.literal("attach.ok"), protocolVersion: z.number().int().positive() }),
  z.object({ type: z.literal("attach.error"), message: z.string() }),
]);

export interface AttachedBroker {
  sendLine(line: string): void;
  onLine(listener: (line: string) => void): void;
  readonly closed: Promise<void>;
  close(): void;
}

export type AcquireResult =
  | { mode: "primary"; lock: ProjectLock }
  | { mode: "attached"; broker: AttachedBroker; holderPid: number };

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
      for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
        const raw = buffer.slice(0, end);
        const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
        buffer = buffer.slice(end + 1);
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
            sendLine(outbound: string): void {
              if (!socket.destroyed && socket.writable) {
                socket.write(`${outbound}\n`);
              }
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
