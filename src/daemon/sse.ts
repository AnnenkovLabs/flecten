import { randomUUID } from "node:crypto";
import { formatCursor } from "../../shared/daemon-protocol.cjs";
import type { Connection } from "./remote/devices";
import { sseMessage, streamHello } from "./wire";
import type { Workspace } from "./workspace";

/** Comment lines keep proxies and idle timers from closing a quiet stream. */
export const SSE_HEARTBEAT_MS = 15_000;
/** A reader this far behind is cut off; it reconnects with its last event id. */
const MAX_QUEUED_CHUNKS = 4_096;

const HEADERS = {
  "content-type": "text/event-stream; charset=utf-8",
  "cache-control": "no-store",
  "x-accel-buffering": "no",
  "x-content-type-options": "nosniff",
} as const;

/**
 * The events of a workspace as server-sent events, for clients that read with plain HTTP.
 * The stream opens with `stream.hello`; every relayed message carries its cursor as the event
 * id, so `Last-Event-ID` on a reconnect continues without a gap or says a reload is needed.
 */
export function eventStream(
  workspace: Workspace,
  epoch: string,
  after: string | undefined,
  signal: AbortSignal,
  heartbeatMs: number = SSE_HEARTBEAT_MS,
  clientId: string = `sse-${randomUUID()}`,
  connect?: (close: () => void) => Connection,
): Response {
  const encoder = new TextEncoder();
  let end = (): void => undefined;
  let level: string | undefined;
  const stream = new ReadableStream<Uint8Array>({
    pull(controller) {
      if (level) {
        controller.enqueue(encoder.encode(level));
        level = undefined;
      }
    },
    start(controller) {
      let open = true;
      let detach = (_released: boolean): void => undefined;
      let timer: ReturnType<typeof setInterval> | undefined;
      const connection = connect?.(() => end());
      end = () => {
        if (!open) return;
        open = false;
        clearInterval(timer);
        signal.removeEventListener("abort", end);
        connection?.detach();
        detach(false);
        try {
          controller.close();
        } catch {
          // The reader already went away.
        }
      };
      const push = (text: string): void => {
        if (!open) return;
        if ((controller.desiredSize ?? 0) < -MAX_QUEUED_CHUNKS) {
          end();
          return;
        }
        controller.enqueue(encoder.encode(text));
      };
      const resumption = workspace.resume(after, clientId);
      const head = workspace.info().cursor;
      const hello = JSON.stringify(streamHello(epoch, head, resumption));
      push(`retry: 2000\nid: ${formatCursor(epoch, head)}\nevent: message\ndata: ${hello}\n\n`);
      for (const entry of resumption.entries) push(sseMessage(epoch, entry.cursor, entry.line));
      detach = workspace.attach({
        clientId,
        local: !connect,
        live(line, meter) {
          const text = `event: message\ndata: ${line}\n\n`;
          if (meter && (controller.desiredSize ?? 0) <= 0) level = text;
          else push(text);
        },
        deliver: (entry) => push(sseMessage(epoch, entry.cursor, entry.line)),
        close: () => end(),
      });
      timer = setInterval(() => push(": ping\n\n"), heartbeatMs);
      signal.addEventListener("abort", end, { once: true });
    },
    cancel() {
      end();
    },
  });
  return new Response(stream, { headers: HEADERS });
}
