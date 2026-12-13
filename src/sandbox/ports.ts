import { createHash } from "node:crypto";
import { mkdir, open, readFile, rm, stat, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { join } from "node:path";
import { z } from "zod";
import { SandboxError } from "./error";

/** Ports of one sandbox: the first is `FLECTEN_PORT`, the rest follow it. */
export const PORT_BLOCK = 10;
/** Above common system ports, below the ephemeral ranges of Linux (32768) and Windows (49152). */
const RANGE_START = 4000;
const RANGE_END = 32_000;
const ATTEMPTS = 128;
const LOOPBACK = ["127.0.0.1", "::1"];
/** A lease file being written by another process looks empty for a moment. */
const WRITE_GRACE_MS = 2000;
/** Ports inside the range that browsers refuse to open. */
const BROWSER_BLOCKED = [
  4045, 4190, 5060, 5061, 6000, 6566, 6665, 6666, 6667, 6668, 6669, 6679, 6697, 10080,
];

const LeaseSchema = z.object({ owner: z.string(), pid: z.number().int().positive() });

/** False for a block that holds a port a browser would refuse. */
export function blockUsable(base: number): boolean {
  return BROWSER_BLOCKED.every((port) => port < base || port >= base + PORT_BLOCK);
}

function bindable(port: number, host: string): Promise<boolean> {
  return new Promise((resolve) => {
    const server = createServer();
    server.unref();
    // A loopback family the machine does not have cannot hold a conflicting listener.
    server.once("error", (error: NodeJS.ErrnoException) =>
      resolve(error.code !== "EADDRINUSE" && error.code !== "EACCES"),
    );
    server.listen({ port, host, exclusive: true }, () => server.close(() => resolve(true)));
  });
}

async function blockFree(base: number): Promise<boolean> {
  for (let port = base; port < base + PORT_BLOCK; port += 1) {
    for (const host of LOOPBACK) {
      if (!(await bindable(port, host))) return false;
    }
  }
  return true;
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === "EPERM";
  }
}

function parse(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

/** Who holds the lease file of a block: this owner, someone who still needs it, or nobody. */
async function holder(file: string, owner: string): Promise<"ours" | "other" | "nobody"> {
  const lease = LeaseSchema.safeParse(parse(await readFile(file, "utf8").catch(() => "")));
  if (lease.success) {
    if (lease.data.owner === owner) return "ours";
    return alive(lease.data.pid) ? "other" : "nobody";
  }
  const info = await stat(file).catch(() => undefined);
  return info !== undefined && Date.now() - info.mtimeMs < WRITE_GRACE_MS ? "other" : "nobody";
}

async function claim(dir: string, base: number, owner: string): Promise<boolean> {
  const file = join(dir, String(base));
  const lease = JSON.stringify({ owner, pid: process.pid });
  for (const lastTry of [false, true]) {
    try {
      // Creating the file is the lease: only one process can create it.
      const handle = await open(file, "wx");
      try {
        await handle.writeFile(lease);
      } finally {
        await handle.close();
      }
      return true;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST" || lastTry) return false;
      const held = await holder(file, owner);
      if (held === "ours") {
        await writeFile(file, lease);
        return true;
      }
      if (held === "other") return false;
      // The owner is gone: its lease is free to take.
      await rm(file, { force: true });
    }
  }
  return false;
}

/**
 * Leases a block of ports for a sandbox and returns its first port. The same owner gets the
 * same block again while it is free, so a dev server address survives a restart.
 */
export async function leasePorts(dir: string, owner: string): Promise<number> {
  await mkdir(dir, { recursive: true });
  const blocks = (RANGE_END - RANGE_START) / PORT_BLOCK;
  const start = createHash("sha256").update(owner).digest().readUInt32BE(0) % blocks;
  for (let attempt = 0; attempt < ATTEMPTS; attempt += 1) {
    const base = RANGE_START + ((start + attempt) % blocks) * PORT_BLOCK;
    if (!blockUsable(base)) continue;
    if (!(await claim(dir, base, owner))) continue;
    if (await blockFree(base)) return base;
    await releasePorts(dir, base);
  }
  throw new SandboxError("ports_exhausted", "No free block of ports for a sandbox.");
}

export async function releasePorts(dir: string, base: number): Promise<void> {
  await rm(join(dir, String(base)), { force: true });
}
