import { z } from "zod";

/** WebRTC set-up between the computer and the headset, relayed by the daemon between paired devices. */
const Message = z.discriminatedUnion("type", [
  z.object({ type: z.literal("peers"), count: z.number() }),
  z.object({ type: z.literal("hello"), role: z.enum(["viewer", "sharer"]) }),
  z.object({ type: z.literal("offer"), sdp: z.string() }),
  z.object({ type: z.literal("answer"), sdp: z.string() }),
  z.object({ type: z.literal("candidate"), candidate: z.looseObject({ candidate: z.string() }) }),
  z.object({ type: z.literal("stop") }),
]);
export type SignalMessage = z.infer<typeof Message>;

export interface Signal {
  send(message: SignalMessage): void;
  close(): void;
}

export function openSignal(receive: (message: SignalMessage) => void): Signal {
  let socket: WebSocket | undefined;
  let closed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  function open(): void {
    const url = new URL("/api/share", location.href);
    url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
    socket = new WebSocket(url);
    socket.onmessage = (event) => {
      let data: unknown;
      try {
        data = JSON.parse(String(event.data));
      } catch {
        return;
      }
      const parsed = Message.safeParse(data);
      if (parsed.success) receive(parsed.data);
    };
    socket.onclose = () => {
      if (!closed) timer = setTimeout(open, 3000);
    };
  }
  open();
  return {
    send(message) {
      if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
    },
    close() {
      closed = true;
      clearTimeout(timer);
      socket?.close();
    },
  };
}
