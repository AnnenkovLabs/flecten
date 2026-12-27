import { z } from "zod";
import type { Link, LinkHandlers, Wire } from "./types";

export interface SocketLike {
  send(data: string): void;
  close(code?: number): void;
  onclose: ((event: never) => void) | null;
  onmessage: ((event: { data: unknown }) => void) | null;
}

const Frame = z.object({
  cursor: z.number().optional(),
  message: z.looseObject({ type: z.string() }),
});
const Hello = z.object({ epoch: z.string(), cursor: z.number(), resumed: z.boolean() });

export interface ResumableOptions {
  create(after: string | null): SocketLike;
  /** Runs before every reconnect, for example to reopen the workspace after a daemon restart. */
  before?(): Promise<void>;
  delay?(failures: number): number;
}

export const backoff = (failures: number): number =>
  (0.5 + Math.random() / 2) * Math.min(15000, 500 * 2 ** failures);

/** A workspace stream that reconnects from its last cursor, so nothing is lost or delivered twice. */
export function resumable(
  options: ResumableOptions,
  handlers: LinkHandlers,
): Pick<Link, "send" | "close"> {
  let socket: SocketLike | undefined;
  let epoch = "";
  let after: string | null = null;
  let last = 0;
  let ready = false;
  let closed = false;
  let failures = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const queue: Array<{ line: string; signal: AbortSignal | undefined }> = [];

  function receive(data: unknown): void {
    let frame: z.infer<typeof Frame>;
    try {
      frame = Frame.parse(JSON.parse(String(data)));
    } catch {
      socket?.close();
      return;
    }
    const { message, cursor } = frame;
    if (message.type === "stream.hello") {
      const hello = Hello.parse(message);
      const gap = after !== null && !hello.resumed;
      epoch = hello.epoch;
      if (!hello.resumed) {
        last = hello.cursor;
        after = `${epoch}-${last}`;
      }
      ready = true;
      failures = 0;
      handlers.state("online");
      // A command its sender has given up on was reported as failed, so it must not run now.
      for (const { line, signal } of queue.splice(0)) if (!signal?.aborted) socket?.send(line);
      if (gap) handlers.gap();
      return;
    }
    if (cursor !== undefined) {
      if (cursor <= last) return;
      last = cursor;
      after = `${epoch}-${cursor}`;
    }
    handlers.message(message as Wire);
  }

  function open(): void {
    const next = options.create(after);
    socket = next;
    next.onmessage = (event) => {
      if (socket === next) receive(event.data);
    };
    next.onclose = () => {
      if (socket !== next || closed) return;
      socket = undefined;
      ready = false;
      handlers.state("offline");
      retry();
    };
  }

  function retry(): void {
    timer = setTimeout(
      async () => {
        try {
          await options.before?.();
          if (!closed) open();
        } catch {
          if (!closed) retry();
        }
      },
      (options.delay ?? backoff)(failures++),
    );
  }

  open();
  return {
    send(command, signal) {
      const line = JSON.stringify({ command });
      if (ready) socket?.send(line);
      else queue.push({ line, signal });
    },
    close() {
      closed = true;
      clearTimeout(timer);
      socket?.close(1000);
    },
  };
}
