import { execFile } from "node:child_process";
import { readdir, readFile, readlink } from "node:fs/promises";
import { promisify } from "node:util";
import { z } from "zod";

export const ListeningPortSchema = z.object({
  port: z.number().int().min(1).max(65535),
  /** Owning program and its working folder, when the system tells. */
  program: z.string().max(256).nullable(),
  cwd: z.string().max(4096).nullable(),
});
export type ListeningPort = z.infer<typeof ListeningPortSchema>;

const LISTEN = "0A";
const ANY_OR_LOOPBACK_6: ReadonlySet<string> = new Set([
  "0".repeat(32),
  `${"0".repeat(24)}01000000`,
]);
const MAPPED = "0000000000000000FFFF0000";

/** `/proc/net/tcp` writes addresses as little-endian hex words. */
function reachable(address: string): boolean {
  if (address.length === 8) return address === "00000000" || address.endsWith("7F");
  if (address.startsWith(MAPPED)) return reachable(address.slice(MAPPED.length));
  return ANY_OR_LOOPBACK_6.has(address);
}

async function linux(): Promise<ListeningPort[]> {
  const uid = String(process.getuid?.());
  const inodes = new Map<string, number>();
  for (const table of ["/proc/net/tcp", "/proc/net/tcp6"]) {
    const text = await readFile(table, "utf8").catch(() => "");
    for (const line of text.split("\n").slice(1)) {
      const field = line.split(" ").filter(Boolean);
      const [address = "", port = ""] = (field[1] ?? "").split(":");
      if (field[3] !== LISTEN || field[7] !== uid || !reachable(address)) continue;
      inodes.set(`socket:[${field[9]}]`, Number.parseInt(port, 16));
    }
  }
  const found = new Map<number, ListeningPort>();
  for (const port of inodes.values()) found.set(port, { port, program: null, cwd: null });
  for (const pid of await readdir("/proc")) {
    if (!Number.isInteger(Number(pid))) continue;
    for (const fd of await readdir(`/proc/${pid}/fd`).catch(() => [])) {
      const port = inodes.get(await readlink(`/proc/${pid}/fd/${fd}`).catch(() => ""));
      if (port === undefined || found.get(port)?.program) continue;
      const comm = await readFile(`/proc/${pid}/comm`, "utf8").catch(() => "");
      const cwd = await readlink(`/proc/${pid}/cwd`).catch(() => null);
      found.set(port, { port, program: comm.trim() || null, cwd });
    }
  }
  return [...found.values()];
}

/** `lsof -F` prints one field per line: `p` pid, `c` command, `n` address of one socket. */
async function mac(signal: AbortSignal): Promise<ListeningPort[]> {
  const user = String(process.getuid?.());
  const { stdout } = await promisify(execFile)(
    "lsof",
    ["-nP", "-a", "-u", user, "-iTCP", "-sTCP:LISTEN", "-F", "cn"],
    { signal, maxBuffer: 4 * 1024 * 1024 },
  );
  const found = new Map<number, ListeningPort>();
  let program: string | null = null;
  for (const line of stdout.split("\n")) {
    if (line.startsWith("c")) program = line.slice(1) || null;
    if (!line.startsWith("n")) continue;
    const colon = line.lastIndexOf(":");
    const host = line.slice(1, colon);
    const port = Number(line.slice(colon + 1));
    if (port && ["*", "127.0.0.1", "[::1]"].includes(host))
      found.set(port, { port, program, cwd: null });
  }
  return [...found.values()];
}

/** TCP ports of this user that answer on loopback. */
export async function listening(signal = AbortSignal.timeout(10_000)): Promise<ListeningPort[]> {
  // ponytail: no list on Windows; `netstat -ano` plus a process lookup when it is asked for.
  const found =
    process.platform === "linux"
      ? await linux()
      : process.platform === "darwin"
        ? await mac(signal).catch(() => [])
        : [];
  return found.sort((left, right) => left.port - right.port).slice(0, 500);
}
