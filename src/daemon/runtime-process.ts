import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { settleChildPipe } from "../util/child-pipe";
import { pumpLines } from "./line-pump";

/** One event line of a runtime never exceeds this, as in the desktop shell reader before. */
export const MAX_RUNTIME_LINE_CHARS = 8 * 1024 * 1024;
/** A runtime gives itself 5 s to shut down; after that the daemon stops waiting. */
const STOP_TIMEOUT_MS = 6_000;
/** A grandchild that inherited a pipe must not hold the exit report forever. */
const DRAIN_TIMEOUT_MS = 2_000;

export interface RuntimeHandlers {
  line(line: string): void;
  oversize(): void;
  stderr(line: string): void;
  exit(code: number | null, signal: string | null): void;
}

export interface RuntimeProcess {
  readonly pid: number;
  send(line: string): void;
  /** Closes stdin, waits for the exit report, and kills a runtime that does not leave. */
  stop(): Promise<void>;
}

export type RuntimeSpawner = (
  cwd: string,
  projectless: boolean,
  handlers: RuntimeHandlers,
) => RuntimeProcess;

export interface RuntimeSpawnerOptions {
  command: readonly string[];
  home?: string;
  profile: string;
  env: Readonly<Record<string, string | undefined>>;
  stopTimeoutMs?: number;
}

/** The compiled agent re-enters itself as a workspace runtime; from source Bun runs the entry. */
export function runtimeCommand(): string[] {
  if (Bun.isStandaloneExecutable) return [process.execPath];
  return [process.execPath, fileURLToPath(new URL("../app/server.ts", import.meta.url))];
}

/**
 * Starts the harness of one workspace as a child that speaks the sidecar JSONL protocol on
 * its pipes. A crash or a runaway run stays inside that child: the daemon and the other
 * workspaces keep answering.
 */
export function createRuntimeSpawner(options: RuntimeSpawnerOptions): RuntimeSpawner {
  const stopTimeoutMs = options.stopTimeoutMs ?? STOP_TIMEOUT_MS;
  return (cwd, projectless, handlers) => {
    const child = Bun.spawn([...options.command], {
      cwd,
      env: {
        ...options.env,
        FLECTEN_CWD: cwd,
        FLECTEN_LINES: cwd === options.home ? "1" : "0",
        FLECTEN_PROFILE: options.profile,
        FLECTEN_PROJECTLESS: projectless ? "1" : "0",
        BUN_FEATURE_FLAG_NO_ORPHANS: "1",
      },
      stdin: "pipe",
      stdout: "pipe",
      stderr: "pipe",
      windowsHide: true,
    });
    const drained = Promise.allSettled([
      pumpLines(child.stdout, MAX_RUNTIME_LINE_CHARS, handlers.line, handlers.oversize),
      pumpLines(child.stderr, MAX_RUNTIME_LINE_CHARS, handlers.stderr, () =>
        handlers.stderr("[stderr line truncated: exceeded size limit]"),
      ),
    ]);
    const finished = child.exited.then(async () => {
      await Promise.race([drained, sleep(DRAIN_TIMEOUT_MS)]);
      handlers.exit(child.exitCode, child.signalCode === null ? null : String(child.signalCode));
    });
    return {
      pid: child.pid,
      send(line) {
        // If the pipe is gone, the exit report fails the pending requests.
        settleChildPipe(() => child.stdin.write(`${line}\n`));
        settleChildPipe(() => child.stdin.flush());
      },
      async stop() {
        try {
          await child.stdin.end();
        } catch {
          // Already closed.
        }
        const timer = setTimeout(() => child.kill("SIGKILL"), stopTimeoutMs);
        try {
          await finished;
        } finally {
          clearTimeout(timer);
        }
      },
    };
  };
}
