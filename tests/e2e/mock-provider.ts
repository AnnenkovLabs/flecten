import { spawn } from "node:child_process";
import { dirname, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

/** The model of an E2E run: a local server that answers as the test tells it to. */

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const mockScript = resolve(repoRoot, "scripts/e2e-mock.mjs");

export interface MockProvider {
  url: string;
  releaseSummary(): Promise<void>;
  stop(): Promise<void>;
}

export interface MockUsage {
  input: number;
  output: number;
  cached: number;
  reasoning: number;
}

export interface MockCall {
  name: string;
  arguments: Record<string, unknown>;
  /** `turn: 1` waits for the results of the first turn's calls. */
  turn?: number;
}

export async function startMockProvider(
  delayMs: number,
  chunkMs: number,
  summaryPauseMs: number,
  reply: string | undefined,
  holdSummary: boolean,
  calls?: MockCall[],
  usage?: MockUsage,
  twinLearning = false,
  recordRequests = false,
): Promise<MockProvider> {
  const child = spawn("bun", [mockScript], {
    cwd: repoRoot,
    env: {
      ...process.env,
      E2E_MOCK_PORT: "0",
      E2E_MOCK_DELAY_MS: String(delayMs),
      E2E_MOCK_CHUNK_MS: String(chunkMs),
      E2E_MOCK_SUMMARY_PAUSE_MS: String(summaryPauseMs),
      E2E_MOCK_HOLD_SUMMARY: holdSummary ? "1" : "0",
      E2E_MOCK_TWIN_LEARNING: twinLearning ? "1" : "0",
      E2E_MOCK_RECORD_REQUESTS: recordRequests ? "1" : "0",
      ...(calls ? { E2E_MOCK_CALLS: JSON.stringify(calls) } : {}),
      ...(usage ? { E2E_MOCK_USAGE: JSON.stringify(usage) } : {}),
      ...(reply === undefined ? {} : { E2E_MOCK_REPLY: reply }),
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  if (!child.stdout || !child.stderr) {
    child.kill("SIGKILL");
    throw new Error("mock provider failed to start: missing stdio pipes");
  }

  child.stderr.on("data", (chunk: Buffer) => process.stderr.write(chunk));
  const lines = createInterface({ input: child.stdout });
  let port: number;
  try {
    port = await new Promise<number>((resolvePort, rejectPort) => {
      const timer = setTimeout(() => {
        rejectPort(new Error("mock provider did not report a port within 10s"));
      }, 10_000);
      child.once("error", (error) => {
        clearTimeout(timer);
        rejectPort(error);
      });
      child.once("exit", (code) => {
        clearTimeout(timer);
        rejectPort(new Error(`mock provider exited before reporting a port (code ${code})`));
      });
      lines.on("line", (line) => {
        try {
          const parsed = JSON.parse(line) as { port?: unknown };
          if (typeof parsed.port === "number") {
            clearTimeout(timer);
            resolvePort(parsed.port);
          }
        } catch {
          // Human-readable startup lines are ignored.
        }
      });
    });
  } catch (error) {
    lines.close();
    child.kill("SIGKILL");
    throw error;
  }

  return {
    url: `http://127.0.0.1:${port}/v1`,
    async releaseSummary() {
      const response = await fetch(`http://127.0.0.1:${port}/control/summary/continue`, {
        method: "POST",
      });
      if (!response.ok) throw new Error(`Cannot release summary: ${response.status}`);
    },
    async stop() {
      lines.close();
      if (child.exitCode !== null || child.signalCode !== null) return;
      child.kill("SIGTERM");
      await Promise.race([
        new Promise<void>((resolveExit) => child.once("exit", () => resolveExit())),
        new Promise<void>((resolveTimeout) => setTimeout(resolveTimeout, 2000)),
      ]);
      if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
    },
  };
}
