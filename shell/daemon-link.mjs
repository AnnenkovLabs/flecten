import { createRequire } from "node:module";

const {
  DAEMON_BEARER_SUBPROTOCOL_PREFIX,
  DAEMON_RELEASE_CLOSE_CODE,
  DAEMON_RESTART_CLOSE_CODE,
  DAEMON_SUBPROTOCOL,
  formatCursor,
} = createRequire(import.meta.url)("../shared/daemon-protocol.cjs");

/**
 * The live connection of this app to one workspace of the daemon. Commands go out as
 * `{"command":{...}}`, messages come in as `{"cursor":N,"message":{...}}`. `from` is the
 * cursor to start reading after; without it the link joins live. If the socket drops while
 * the daemon lives, the link reconnects once from its last cursor, so nothing is lost or
 * repeated; when that is not possible it says so instead of guessing.
 */
export function connectWorkspace({
  record,
  workspaceId,
  clientId,
  from = null,
  onMessage,
  onInvalid,
  onGap,
  onLost,
  log = () => undefined,
  WebSocketImpl = globalThis.WebSocket,
}) {
  let socket = null;
  let ready = false;
  let closed = false;
  let retried = false;
  let epoch = from === null ? null : record.epoch;
  let cursor = from;
  const queued = [];

  function lose(reason, restarting = false) {
    if (closed) return;
    closed = true;
    queued.length = 0;
    onLost(reason, restarting);
  }

  function handle(data, resuming) {
    let frame;
    try {
      frame = JSON.parse(data);
    } catch {
      frame = null;
    }
    const message = frame && typeof frame === "object" ? frame.message : null;
    if (!message || typeof message !== "object" || Array.isArray(message)) {
      onInvalid();
      return;
    }
    if (message.type === "stream.hello") {
      const missed = resuming && message.resumed !== true;
      epoch = message.epoch;
      if (message.resumed !== true) cursor = message.cursor;
      ready = true;
      retried = false;
      // Events between the two connections are gone: the window has to reload its state.
      if (missed) {
        queued.length = 0;
        onGap();
        return;
      }
      for (const line of queued.splice(0)) socket?.send(line);
      return;
    }
    if (message.type === "stream.error") {
      log(`flectend: ${message.message}`);
      return;
    }
    if (typeof frame.cursor === "number") cursor = frame.cursor;
    onMessage(message);
  }

  function open(resuming) {
    const url = new URL(`/v1/workspaces/${workspaceId}/socket`, record.url);
    url.protocol = "ws:";
    url.searchParams.set("client", clientId);
    if (epoch !== null && cursor !== null) {
      url.searchParams.set("after", formatCursor(epoch, cursor));
    }
    // The token travels as a subprotocol: it never appears in a URL, a log or a proxy.
    const ws = new WebSocketImpl(url.href, [
      DAEMON_SUBPROTOCOL,
      `${DAEMON_BEARER_SUBPROTOCOL_PREFIX}${record.token}`,
    ]);
    socket = ws;
    ready = false;
    ws.onmessage = (event) => {
      if (socket === ws && typeof event.data === "string") handle(event.data, resuming);
    };
    ws.onerror = () => undefined;
    ws.onclose = (event) => {
      if (socket !== ws) return;
      socket = null;
      const wasReady = ready;
      ready = false;
      if (closed) return;
      if (event?.code === DAEMON_RESTART_CLOSE_CODE) {
        lose("the service is restarting", true);
        return;
      }
      if (wasReady && !retried) {
        retried = true;
        open(true);
        return;
      }
      lose("the connection to the core was lost");
    };
  }

  open(false);

  return {
    send(command) {
      const line = JSON.stringify({ command });
      if (ready && socket) socket.send(line);
      else queued.push(line);
    },
    /** Lets go of the workspace on purpose, so the daemon need not wait for a reconnect. */
    close() {
      if (closed) return;
      closed = true;
      queued.length = 0;
      try {
        socket?.close(DAEMON_RELEASE_CLOSE_CODE);
      } catch {}
      socket = null;
    },
  };
}
