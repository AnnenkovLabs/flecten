import { createSocket } from "node:dgram";
import { networkInterfaces } from "node:os";
import { z } from "zod";

const SEND_MS = 5_000;
const PORTS = [9, 7] as const;
export const MacSchema = z.mac();

export type Sender = (
  packet: Buffer,
  address: string,
  port: number,
  signal: AbortSignal,
) => Promise<void>;

const interfaces = () =>
  Object.values(networkInterfaces())
    .flatMap((entries) => entries ?? [])
    .filter((entry) => !entry.internal);

/** Hardware addresses of the network cards of this computer, for others to wake it. */
export function hardwareAddresses() {
  const macs = interfaces()
    .map((entry) => entry.mac)
    .filter((mac) => mac !== "00:00:00:00:00:00");
  return [...new Set(macs)].slice(0, 8);
}

/** The limited broadcast and the directed one of every IPv4 network this computer is in. */
function broadcasts() {
  const found = new Set(["255.255.255.255"]);
  for (const { family, address, netmask } of interfaces()) {
    if (family !== "IPv4") continue;
    const mask = netmask.split(".").map(Number);
    const bytes = address.split(".").map(Number);
    found.add(bytes.map((byte, index) => byte | (255 ^ (mask[index] ?? 255))).join("."));
  }
  return [...found];
}

const udp: Sender = (packet, address, port, signal) =>
  new Promise((resolve, reject) => {
    const socket = createSocket({ type: "udp4", signal });
    let failed: Error | null = null;
    const done = (error: Error | null) => {
      failed = error;
      socket.close();
    };
    socket.once("error", done);
    socket.once("close", () => {
      if (failed || signal.aborted) reject(failed ?? signal.reason);
      else resolve();
    });
    socket.bind(0, () => {
      socket.setBroadcast(true);
      socket.send(packet, port, address, done);
    });
  });

/** Sends a Wake-on-LAN packet for every address; fails only when nothing could be sent. */
export async function wakeUp(macs: readonly string[], send: Sender = udp) {
  const signal = AbortSignal.timeout(SEND_MS);
  const sent = await Promise.allSettled(
    macs.flatMap((mac) => {
      const bytes = Buffer.from(mac.replaceAll(":", ""), "hex");
      const packet = Buffer.concat([Buffer.alloc(6, 0xff), ...Array(16).fill(bytes)]);
      return broadcasts().flatMap((address) =>
        PORTS.map((port) => send(packet, address, port, signal)),
      );
    }),
  );
  if (!sent.some((result) => result.status === "fulfilled"))
    throw new Error("No wake packet could be sent.");
}
