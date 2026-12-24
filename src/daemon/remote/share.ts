import { problem } from "../problem";
import type { Connection, Devices } from "./devices";

export interface ShareData {
  share: { deviceId: string; connection?: Connection };
}

const MAX_SOCKETS = 8;
const MAX_FRAME_BYTES = 64 * 1024;

export function shareSockets(devices: Devices) {
  const sockets = new Set<Bun.ServerWebSocket<ShareData>>();
  let upgrades = 0;
  function announce() {
    const frame = JSON.stringify({ type: "peers", count: sockets.size });
    for (const socket of sockets) socket.sendText(frame);
  }
  return {
    upgrade(server: Bun.Server<unknown>, request: Request, deviceId: string, renew?: string) {
      if (sockets.size + upgrades >= MAX_SOCKETS)
        return problem(400, "upgrade_failed", "too many share sockets");
      const data: ShareData = { share: { deviceId } };
      upgrades++;
      if (server.upgrade(request, { data, ...(renew ? { headers: { "set-cookie": renew } } : {}) }))
        return undefined;
      upgrades--;
      return problem(400, "upgrade_failed", "WebSocket upgrade failed");
    },
    open(socket: Bun.ServerWebSocket<ShareData>) {
      upgrades--;
      const { share } = socket.data;
      share.connection = devices.connect(share.deviceId, () => {
        if (sockets.delete(socket)) announce();
        socket.close(1001, "device disconnected");
      });
      sockets.add(socket);
      announce();
    },
    message(socket: Bun.ServerWebSocket<ShareData>, frame: string | Buffer) {
      if (!sockets.has(socket)) return;
      if (typeof frame !== "string") return socket.close(1003, "expected a text frame");
      if (Buffer.byteLength(frame) > MAX_FRAME_BYTES) return socket.close(1009, "frame too large");
      for (const peer of sockets) {
        if (peer !== socket) peer.sendText(frame);
      }
    },
    close(socket: Bun.ServerWebSocket<ShareData>) {
      socket.data.share.connection?.detach();
      if (sockets.delete(socket)) announce();
    },
  };
}
