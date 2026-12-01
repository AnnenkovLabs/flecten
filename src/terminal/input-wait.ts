import { readdir, readFile, readlink } from "node:fs/promises";

/** Wait channels of a read() blocked on a terminal; poll, select and epoll waits are not input waits. */
const TTY_READ_WCHANS = new Set(["n_tty_read", "wait_woken"]);
/** read(2) on x86_64 and on the generic syscall table used by arm64 and riscv64. */
const READ_SYSCALLS = new Set(["0", "63"]);

export interface InputWaitStatus {
  readonly waiting: boolean;
}

export function parseProcStatTpgid(statLine: string): { pgrp: number; tpgid: number } | undefined {
  const closeParen = statLine.lastIndexOf(")");
  if (closeParen < 0) return undefined;
  const fields = statLine
    .slice(closeParen + 1)
    .trim()
    .split(" ")
    .filter((part) => part.length > 0);
  if (fields.length < 6) return undefined;
  const pgrp = Number.parseInt(fields[2] ?? "", 10);
  const tpgid = Number.parseInt(fields[5] ?? "", 10);
  if (!Number.isFinite(pgrp) || !Number.isFinite(tpgid)) return undefined;
  return { pgrp, tpgid };
}

async function procText(path: string): Promise<string | undefined> {
  try {
    return await readFile(path, "utf8");
  } catch {
    return undefined;
  }
}

async function isTerminalFd(pid: number, fd: number): Promise<boolean> {
  try {
    const target = await readlink(`/proc/${pid}/fd/${fd}`);
    return target.startsWith("/dev/pts/") || target.startsWith("/dev/tty");
  } catch {
    return false;
  }
}

/** True when the process sleeps inside read() on a terminal descriptor. */
export async function blockedOnTerminalRead(pid: number): Promise<boolean> {
  const wchan = (await procText(`/proc/${pid}/wchan`))?.trim();
  if (!wchan || !TTY_READ_WCHANS.has(wchan)) return false;
  const syscall = (await procText(`/proc/${pid}/syscall`))?.trim();
  // Without the syscall view only the terminal-specific wait channel is trustworthy.
  if (!syscall) return wchan === "n_tty_read";
  const [number, fdField] = syscall.split(" ");
  if (!number || !READ_SYSCALLS.has(number) || !fdField) return false;
  const fd = Number.parseInt(fdField, 16);
  return Number.isInteger(fd) && fd >= 0 && (await isTerminalFd(pid, fd));
}

async function directChildren(pid: number): Promise<number[]> {
  const children = new Set<number>();
  let threads: string[];
  try {
    threads = await readdir(`/proc/${pid}/task`);
  } catch {
    return [];
  }
  for (const thread of threads) {
    const raw = await procText(`/proc/${pid}/task/${thread}/children`);
    for (const part of raw?.trim().split(" ") ?? []) {
      const child = Number.parseInt(part, 10);
      if (Number.isInteger(child) && child > 0) children.add(child);
    }
  }
  return [...children];
}

/**
 * Linux only: true when the command running in the shell's terminal is blocked reading input.
 * The shell itself waiting at its prompt does not count; the foreground group leader and the
 * shell's direct children are checked for a read() on a terminal descriptor.
 */
export async function isWaitingForTerminalInput(shellPid: number): Promise<boolean> {
  if (process.platform !== "linux" || !Number.isInteger(shellPid) || shellPid <= 0) return false;
  const shell = parseProcStatTpgid((await procText(`/proc/${shellPid}/stat`)) ?? "");
  if (!shell || shell.tpgid <= 0) return false;
  const candidates = new Set<number>(await directChildren(shellPid));
  if (shell.tpgid !== shellPid) candidates.add(shell.tpgid);
  for (const pid of candidates) {
    const stat = parseProcStatTpgid((await procText(`/proc/${pid}/stat`)) ?? "");
    if (!stat || stat.pgrp !== shell.tpgid) continue;
    if (await blockedOnTerminalRead(pid)) return true;
  }
  return false;
}

/** Linux-only probe; other platforms and missing pids report running. */
export async function detectWaitingForInput(pid: number | undefined): Promise<InputWaitStatus> {
  if (pid === undefined) return { waiting: false };
  return { waiting: await isWaitingForTerminalInput(pid) };
}
