import { createRuntimeSpawner } from "../../src/daemon/runtime-process";
import { runBatchExec } from "../../src/tools/batch-exec/run";
import { LspClient } from "../../src/tools/diagnostics/lsp";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

/**
 * Stands in for the agent process: a stray rejection must be able to end it, which the test
 * runner itself would hide. Prints one line once the scenario and a grace period are over.
 */
const [scenario, cwd] = process.argv.slice(2);
const LARGE = "x".repeat(400_000);
const GRACE_MS = 300;

async function batchExec(code: string, timeoutMs: number): Promise<unknown> {
  const context: ToolContext = {
    sessionId: "s_child_pipe",
    cwd: cwd ?? process.cwd(),
    signal: new AbortController().signal,
    logDir: `${cwd}/logs`,
    scratchDir: `${cwd}/scratch`,
    limits: {
      maxOutputBytes: 50_000,
      maxOutputLines: 2_000,
      bashTimeoutMs: 10_000,
      readLimitLines: 2_000,
    },
    reads: new ReadTracker(),
    invokeTool: async () => {
      await Bun.sleep(200);
      return { ok: true, output: LARGE };
    },
  };
  const result = await runBatchExec({ code, timeoutMs }, context);
  return { ok: result.ok, error: result.error };
}

/** Parallel calls are sent, then the script stops reading their large replies. */
function blockedReader(blockMs: number, ending: string): string {
  return `for (let i = 0; i < 8; i += 1) read("file-" + i).catch(() => {});
await Bun.sleep(50);
const start = Date.now();
while (Date.now() - start < ${blockMs}) {}
${ending}`;
}

async function runtimeExit(): Promise<unknown> {
  const { promise, resolve } = Promise.withResolvers<number | null>();
  const spawn = createRuntimeSpawner({
    command: [process.execPath, "-e", "setTimeout(() => process.exit(3), 300)"],
    profile: "test",
    env: process.env,
  });
  const runtime = spawn(cwd ?? process.cwd(), true, {
    line: () => {},
    oversize: () => {},
    stderr: () => {},
    exit: resolve,
  });
  for (let i = 0; i < 4; i += 1) runtime.send(LARGE);
  return { code: await promise };
}

/** Answers `initialize`, then never reads the large document and exits. */
const LSP_SERVER = `const body = JSON.stringify({ jsonrpc: "2.0", id: 1, result: {} });
process.stdout.write("Content-Length: " + body.length + "\\r\\n\\r\\n" + body);
setTimeout(() => process.exit(0), 400);`;

async function lspExit(): Promise<unknown> {
  const client = new LspClient(cwd ?? process.cwd(), {
    id: "fake",
    languageId: "fake",
    cmd: [process.execPath, "-e", LSP_SERVER],
  });
  // Larger than the buffer Bun fills before a write turns into a pending promise.
  const diagnostics = await client.check(`${cwd}/a.fake`, LARGE.repeat(8));
  await client.dispose();
  return { answered: diagnostics !== undefined };
}

async function main(): Promise<void> {
  let outcome: unknown;
  if (scenario === "timeout") outcome = await batchExec(blockedReader(10_000, "return 1;"), 1_000);
  else if (scenario === "early-exit")
    outcome = await batchExec(blockedReader(600, "process.exit(0);"), 10_000);
  else if (scenario === "lsp-exit") outcome = await lspExit();
  else outcome = await runtimeExit();
  await Bun.sleep(GRACE_MS);
  process.stdout.write(`${JSON.stringify(outcome)}\n`);
}

void main();
