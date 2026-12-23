import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { killProcessTree } from "../terminal/process-tree";
import { shellCommand } from "../terminal/shell";
import { SandboxError } from "./error";

const OUTPUT_TAIL = 4000;
/**
 * The longest a new sandbox can take: 3 min of checkout, 30 min of setup and a minute to spare.
 * Every hop that waits for one adds a minute to the hop inside it, so the inner side answers first.
 */
export const SANDBOX_WAIT_MS = 34 * 60_000;

/** `.flecten/sandbox.json` of a project: how a fresh sandbox becomes runnable. */
export const SandboxProjectConfigSchema = z
  .object({
    /** Commands run once in a new sandbox, in order, such as a dependency install. */
    setup: z.array(z.string().trim().min(1).max(4000)).max(16).default([]),
    setupTimeoutSeconds: z.number().int().positive().max(1800).default(300),
  })
  .strict();
export type SandboxProjectConfig = z.infer<typeof SandboxProjectConfigSchema>;

export interface SetupResult {
  ok: boolean;
  /** The command that failed or ran last, with the end of its output. */
  command: string;
  output: string;
}

/** Reads the sandbox settings of the checkout; undefined when the project has none. */
export async function loadSandboxConfig(top: string): Promise<SandboxProjectConfig | undefined> {
  const path = join(top, ".flecten", "sandbox.json");
  const text = await readFile(path, "utf8").catch(() => undefined);
  if (text === undefined) return undefined;
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    throw new SandboxError("invalid_config", `${path} is not valid JSON.`);
  }
  const parsed = SandboxProjectConfigSchema.safeParse(raw);
  if (!parsed.success) {
    const issue = parsed.error.issues[0];
    throw new SandboxError(
      "invalid_config",
      `${path}: ${issue?.path.join(".") || "(root)"}: ${issue?.message ?? "invalid"}`,
    );
  }
  return parsed.data;
}

async function tailOf(stream: ReadableStream<Uint8Array>): Promise<string> {
  const decoder = new TextDecoder();
  let text = "";
  for await (const chunk of stream) {
    text = `${text}${decoder.decode(chunk, { stream: true })}`.slice(-OUTPUT_TAIL);
  }
  return text;
}

/**
 * Runs the setup commands of a project inside a new sandbox. The first failure stops the
 * rest; a command that outlives the time limit is killed with everything it started.
 */
export async function runSetup(input: {
  commands: readonly string[];
  cwd: string;
  env: Record<string, string>;
  timeoutMs: number;
}): Promise<SetupResult> {
  const deadline = Date.now() + input.timeoutMs;
  let last: SetupResult = { ok: true, command: "", output: "" };
  for (const command of input.commands) {
    const proc = Bun.spawn({
      ...(process.platform === "win32"
        ? shellCommand("cmd.exe", command)
        : { cmd: ["sh", "-c", command] }),
      cwd: input.cwd,
      env: { ...process.env, ...input.env },
      stdin: "ignore",
      stdout: "pipe",
      stderr: "pipe",
    });
    let timedOut = false;
    const timer = setTimeout(
      () => {
        timedOut = true;
        try {
          killProcessTree(proc.pid, "SIGKILL", false);
        } catch {
          // The command ended on its own between the timer and the kill.
        }
        proc.kill("SIGKILL");
      },
      Math.max(0, deadline - Date.now()),
    );
    const [code, stdout, stderr] = await Promise.all([
      proc.exited,
      tailOf(proc.stdout),
      tailOf(proc.stderr),
    ]);
    clearTimeout(timer);
    const output = [stdout.trim(), stderr.trim()].filter((part) => part.length > 0).join("\n");
    last = {
      ok: code === 0 && !timedOut,
      command,
      output: timedOut ? `${output}\n(stopped: setup time limit reached)`.trim() : output,
    };
    if (!last.ok) return last;
  }
  return last;
}
