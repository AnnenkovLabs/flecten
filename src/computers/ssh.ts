import { type AddressInfo, createConnection, createServer } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import script from "../../install/computer.sh" with { type: "text" };
import packageJson from "../../package.json";
import {
  type ComputerErrorCode,
  ComputerErrorCodeSchema,
  type ComputerStep,
  ComputerStepSchema,
} from "../../shared/computers";
import { DaemonError } from "../daemon/problem";
import { redact } from "../util/redact";

export { sshHosts } from "./ssh-config";

export interface SshReady {
  port: number;
  code: string | null;
}
export interface SshTunnel {
  readonly url: string;
  readonly closed: Promise<void>;
  close(): void;
}
type Env = Readonly<Record<string, string | undefined>>;

const OPTIONS = [
  "-T",
  ...["-o", "BatchMode=yes"],
  ...["-o", "ConnectTimeout=10"],
  ...["-o", "ServerAliveInterval=15"],
  ...["-o", "ServerAliveCountMax=3"],
];
const PREPARE_MS = 40_000;
const INSTALL_MS = 600_000;
const TUNNEL_MS = 20_000;

/** One argument for `ssh`: no option, no whitespace, no control characters. */
const Host = z
  .string()
  .min(1)
  .max(255)
  .refine(
    (host) =>
      !host.startsWith("-") &&
      [...host].every((c) => c > " " && (c < "\x7f" || c > "\x9f") && c.trim() !== ""),
  );
const Ready = z.object({
  port: z.number().int().min(1).max(65535),
  code: z.string().length(12).nullable(),
});

function failure(reason: ComputerErrorCode, detail: string): DaemonError {
  const message = redact(detail).trim().slice(-300) || `SSH failed: ${reason}`;
  return new DaemonError(409, "command_refused", message, reason);
}

// The only place where text is read: `ssh` exits with 255 for every failure of its own
// and says which one only on stderr, in these fixed English messages.
function sshFailure(stderr: string): ComputerErrorCode {
  if (stderr.includes("Host key verification failed")) return "ssh_host_key";
  if (stderr.includes("Permission denied")) return "ssh_login";
  return "ssh_unreachable";
}

function start(
  host: string,
  options: string[],
  command: string[],
  env: Env | undefined,
  signal: AbortSignal,
  stdin: Uint8Array | "ignore",
) {
  signal.throwIfAborted();
  if (!Host.safeParse(host).success) throw failure("bad_address", "not an SSH destination");
  const source = env ?? process.env;
  const ssh = Bun.which("ssh", { PATH: source.PATH ?? "" });
  if (!ssh) throw failure("ssh_client", "ssh is not installed on this computer");
  return Bun.spawn([ssh, ...OPTIONS, ...options, "--", host, ...command], {
    stdin,
    stdout: "pipe",
    stderr: "pipe",
    signal,
    windowsHide: true,
    env: { ...source, LC_ALL: "C", BUN_FEATURE_FLAG_NO_ORPHANS: "1" },
  });
}

/** Reads a pipe of `ssh`. A helper of `ssh` may keep it open, so it gets one second after the exit. */
async function drain(
  stream: ReadableStream<Uint8Array>,
  exited: Promise<number>,
  take: (text: string) => void,
): Promise<void> {
  const reader = stream.getReader();
  const decoder = new TextDecoder();
  void exited.then(() => setTimeout(() => void reader.cancel(), 1_000).unref());
  for (let part = await reader.read(); !part.done; part = await reader.read())
    take(decoder.decode(part.value, { stream: true }));
}

function readyLine(text: string): SshReady | undefined {
  try {
    return Ready.safeParse(JSON.parse(text)).data;
  } catch {
    return undefined;
  }
}

/** Finds or installs Flecten on `host`, starts it and asks it for a port and a pairing code. */
export async function prepareSsh(
  host: string,
  options: {
    install: boolean;
    pair: boolean;
    step(step: ComputerStep): void;
    signal: AbortSignal;
    env?: Env;
  },
): Promise<SshReady> {
  const { install, pair, step, signal, env } = options;
  step("connecting");
  const limit = AbortSignal.timeout(install ? INSTALL_MS : PREPARE_MS);
  const child = start(
    host,
    [],
    ["sh", "-s", "--", packageJson.version, install ? "1" : "0", pair ? "1" : "0"],
    env,
    AbortSignal.any([signal, limit]),
    new TextEncoder().encode(script),
  );
  let pending = "";
  let errors = "";
  let began = false;
  let ready: SshReady | undefined;
  let refused: ComputerErrorCode | undefined;
  // Lines without the prefix are a login banner or the like.
  const line = (text: string) => {
    const [mark, kind, ...rest] = text.split(" ");
    if (mark !== "flecten") return;
    const value = rest.join(" ");
    if (kind === "ready") ready = readyLine(value);
    else if (kind === "fail") refused = ComputerErrorCodeSchema.safeParse(value).data;
    else if (kind === "step") {
      const next = ComputerStepSchema.safeParse(value);
      if (!next.success) return;
      began = true;
      step(next.data);
    }
  };
  let status: number;
  try {
    await Promise.all([
      drain(child.stdout, child.exited, (text) => {
        const lines = (pending + text).split("\n");
        pending = (lines.pop() ?? "").slice(-4096);
        lines.forEach(line);
      }),
      drain(child.stderr, child.exited, (text) => {
        errors = (errors + text).slice(-4096);
      }),
    ]);
    status = await child.exited;
  } finally {
    child.kill();
  }
  signal.throwIfAborted();
  if (status === 0 && ready) return ready;
  if (limit.aborted) throw failure("ssh_unreachable", "the computer did not finish in time");
  if (status === 255) throw failure(sshFailure(errors), errors);
  // Without a single step there is no POSIX shell on the other side to run the script.
  throw failure(refused ?? (began ? "ssh_start" : "ssh_unsupported"), errors);
}

/** Listens on a loopback port for a moment and returns it; 0 picks a free one. */
const borrow = (port: number) =>
  new Promise<number>((done, reject) => {
    const server = createServer();
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => {
      const taken = (server.address() as AddressInfo).port;
      server.close(() => done(taken));
    });
  });

const connects = (port: number) =>
  new Promise<boolean>((done) => {
    const socket = createConnection({ host: "127.0.0.1", port });
    const end = (open: boolean) => {
      socket.destroy();
      done(open);
    };
    socket.setTimeout(1_000, () => end(false));
    socket.once("connect", () => end(true));
    socket.once("error", () => end(false));
  });

/** Forwards a free local port to the loopback `port` of `host` until closed or aborted. */
export async function openTunnel(
  host: string,
  port: number,
  options: { signal: AbortSignal; env?: Env },
): Promise<SshTunnel> {
  const { signal, env } = options;
  const limit = AbortSignal.timeout(TUNNEL_MS);
  for (let attempt = 1; ; attempt += 1) {
    const local = await borrow(0);
    const child = start(
      host,
      [
        "-N",
        ...["-o", "ExitOnForwardFailure=yes"],
        // Through a shared master the forwarding would stay after this process is gone.
        ...["-o", "ControlPath=none"],
        ...["-L", `127.0.0.1:${local}:127.0.0.1:${port}`],
      ],
      [],
      env,
      signal,
      "ignore",
    );
    const alive = () => child.exitCode === null && child.signalCode === null;
    const closed = child.exited.then(() => {});
    let errors = "";
    const read = drain(child.stderr, child.exited, (text) => {
      errors = (errors + text).slice(-4096);
    });
    while (alive() && !limit.aborted) {
      if ((await connects(local)) && alive())
        return { url: `http://127.0.0.1:${local}`, closed, close: () => child.kill() };
      await sleep(100);
    }
    const late = alive();
    child.kill();
    const status = await child.exited;
    await read;
    signal.throwIfAborted();
    if (late) throw failure("ssh_unreachable", errors);
    // Something else may have taken the port before `ssh` could listen on it.
    const free = await borrow(local).then(
      () => true,
      () => false,
    );
    if (!free && attempt < 3) continue;
    throw failure(status === 255 ? sshFailure(errors) : "ssh_unreachable", errors);
  }
}
