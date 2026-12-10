import type { ToolResult } from "../types";

export interface ShadowVerifierOptions {
  readonly cwd: string;
  readonly command: string;
  readonly timeoutMs?: number;
  readonly signal: AbortSignal;
}

interface ShadowRun {
  readonly epoch: number;
  readonly controller: AbortController;
  readonly promise: Promise<ToolResult>;
}

const DEFAULT_TIMEOUT_MS = 30_000;
const MAX_OUTPUT_CHARS = 12_000;

function normalizeCommand(command: string): string {
  return command.trim().split(" ").filter(Boolean).join(" ");
}

async function runCheckCommand(
  cwd: string,
  command: string,
  timeoutMs: number,
  signal: AbortSignal,
): Promise<ToolResult> {
  const started = performance.now();
  const shell = process.platform === "win32" ? ["cmd", "/c", command] : ["bash", "-lc", command];
  let proc: ReturnType<typeof Bun.spawn>;
  try {
    proc = Bun.spawn({ cmd: shell, cwd, stdout: "pipe", stderr: "pipe" });
  } catch (error) {
    return {
      ok: false,
      output: "",
      error: `Shadow check failed to spawn: ${error instanceof Error ? error.message : String(error)}`,
    };
  }

  let timedOut = false;
  const kill = () => {
    try {
      proc.kill();
    } catch {}
  };
  const onAbort = () => kill();
  if (signal.aborted) kill();
  else signal.addEventListener("abort", onAbort, { once: true });
  const timer = setTimeout(() => {
    timedOut = true;
    kill();
  }, timeoutMs);

  try {
    const [stdout, stderr, exitCode] = await Promise.all([
      proc.stdout && typeof proc.stdout !== "number"
        ? new Response(proc.stdout).text()
        : Promise.resolve(""),
      proc.stderr && typeof proc.stderr !== "number"
        ? new Response(proc.stderr).text()
        : Promise.resolve(""),
      proc.exited,
    ]);
    const combined = [stdout, stderr].filter((part) => part.length > 0).join("\n");
    const clipped =
      combined.length > MAX_OUTPUT_CHARS
        ? `${combined.slice(0, MAX_OUTPUT_CHARS)}\n[output truncated]`
        : combined;
    const durationMs = Math.round(performance.now() - started);
    const data = {
      kind: "terminal",
      command,
      exitCode,
      output: clipped,
      truncated: combined.length > MAX_OUTPUT_CHARS,
      timedOut,
      aborted: signal.aborted,
      sandboxed: false,
      durationMs,
      shadowSpeculative: true,
    };
    if (signal.aborted) {
      return { ok: false, output: clipped, error: "Command aborted", data };
    }
    if (timedOut) {
      return { ok: false, output: clipped, error: `Command timed out after ${timeoutMs}ms`, data };
    }
    if (exitCode !== 0) {
      return {
        ok: false,
        output: clipped,
        error: `Command exited with code ${exitCode} (speculative)`,
        data,
      };
    }
    return { ok: true, output: clipped, data };
  } finally {
    clearTimeout(timer);
    signal.removeEventListener("abort", onAbort);
  }
}

/**
 * Epoch-fenced shadow verification runner (Spex pattern):
 * after a file mutation, starts the detected test/check command in the background while the
 * model generates its next turn. Any matching bash call at the same epoch consumes the result
 * immediately; any newer mutation cancels the stale run.
 */
export class ShadowVerifier {
  readonly #cwd: string;
  readonly #command: string;
  readonly #normalized: string;
  readonly #timeoutMs: number;
  readonly #signal: AbortSignal;
  #epoch = 0;
  #active: ShadowRun | undefined;

  constructor(options: ShadowVerifierOptions) {
    this.#cwd = options.cwd;
    this.#command = options.command;
    this.#normalized = normalizeCommand(options.command);
    this.#timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
    this.#signal = options.signal;
  }

  get epoch(): number {
    return this.#epoch;
  }

  onMutation(): void {
    this.#epoch += 1;
    this.#cancelActive();
    if (this.#signal.aborted) return;
    const controller = new AbortController();
    const combined = AbortSignal.any([this.#signal, controller.signal]);
    const epoch = this.#epoch;
    const promise = runCheckCommand(this.#cwd, this.#command, this.#timeoutMs, combined);
    promise.catch(() => undefined);
    this.#active = { epoch, controller, promise };
  }

  async tryConsume(command: string): Promise<ToolResult | undefined> {
    if (!this.#active || this.#active.epoch !== this.#epoch) return undefined;
    if (normalizeCommand(command) !== this.#normalized) return undefined;
    const entry = this.#active;
    this.#active = undefined;
    const result = await entry.promise;
    if (entry.epoch !== this.#epoch) return undefined;
    return result;
  }

  dispose(): void {
    this.#epoch += 1;
    this.#cancelActive();
  }

  #cancelActive(): void {
    if (!this.#active) return;
    this.#active.controller.abort();
    this.#active = undefined;
  }
}
