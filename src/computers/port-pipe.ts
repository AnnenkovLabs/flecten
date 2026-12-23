import type { Socket } from "node:net";
import { z } from "zod";

/** Bytes one side may send before the other says its TCP took them: backpressure through any tunnel. */
const WINDOW = 1024 * 1024;
/** Text frames between the two ends; binary frames are the bytes of the connection. */
const Control = z.union([
  z.strictObject({ ack: z.number().int().positive() }),
  z.strictObject({ end: z.literal(true) }),
]);

export interface PipeLink {
  send(data: string | Uint8Array<ArrayBuffer>): void;
  close(): void;
}

export interface Pipe {
  message(data: string | Uint8Array): void;
  /** The link is gone. */
  closed(): void;
}

/**
 * Carries one TCP connection over a WebSocket, the same code at both ends. The socket must allow
 * half open connections: the end of one direction travels as `{"end":true}`.
 */
export function pipe(tcp: Socket, link: PipeLink): Pipe {
  let unacked = 0;
  let ended = false;
  tcp.on("data", (chunk: Buffer) => {
    unacked += chunk.length;
    link.send(chunk as Buffer<ArrayBuffer>);
    if (unacked >= WINDOW) tcp.pause();
  });
  tcp.on("end", () => link.send(JSON.stringify({ end: true })));
  tcp.on("error", () => link.close());
  tcp.on("close", () => link.close());
  tcp.resume();
  return {
    message(data) {
      if (typeof data !== "string") {
        tcp.write(data, (error) => {
          if (!error) link.send(JSON.stringify({ ack: data.byteLength }));
        });
        return;
      }
      let json: unknown;
      try {
        json = JSON.parse(data);
      } catch {
        return link.close();
      }
      const control = Control.safeParse(json);
      if (!control.success) return link.close();
      if ("ack" in control.data) {
        unacked -= control.data.ack;
        if (unacked < WINDOW) tcp.resume();
      } else {
        ended = true;
        tcp.end();
      }
    },
    closed() {
      // After an orderly end the last bytes are still on their way into the socket.
      if (!ended) tcp.destroy();
    },
  };
}
