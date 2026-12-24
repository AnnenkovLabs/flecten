import { existsSync } from "node:fs";
import { mkdir, rm } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { killProcessTree } from "../../terminal/process-tree";
import { voiceHome } from "./install";
import worker from "./speech-worker.py" with { type: "text" };

const SetupResult = z.object({ ready: z.boolean(), message: z.string().max(8192) });
export type SpeechSetup = z.infer<typeof SetupResult>;
const WorkerError = z.object({ error: z.string().max(8192) });
const PACKAGE = "supertonic==1.3.1";

export const pythonEnv = {
  PYTHONUNBUFFERED: "1",
  PYTHONUTF8: "1",
  PYTHONIOENCODING: "utf-8",
  HF_HUB_DISABLE_TELEMETRY: "1",
};

const runtimeDir = () => join(voiceHome(), "runtimes", "supertonic");

function runtimePython(): string {
  return join(runtimeDir(), process.platform === "win32" ? "Scripts/python.exe" : "bin/python");
}

async function bounded(stream: ReadableStream<Uint8Array>, limit: number): Promise<string> {
  const decoder = new TextDecoder();
  let result = "";
  let size = 0;
  for await (const chunk of stream) {
    const remaining = Math.max(0, limit - size);
    result += decoder.decode(chunk.subarray(0, remaining), { stream: true });
    size += chunk.byteLength;
  }
  return result + decoder.decode();
}

async function run(cmd: string[], signal: AbortSignal): Promise<string> {
  signal.throwIfAborted();
  let processHandle: Bun.Subprocess<"ignore", "pipe", "pipe">;
  try {
    processHandle = Bun.spawn({
      cmd,
      stdin: "ignore",
      stdout: "pipe",
      stderr: "pipe",
      env: { ...process.env, ...pythonEnv },
      windowsHide: true,
    });
  } catch {
    throw new Error("Spoken answers need Python 3.9 or newer. Install it and try again.");
  }
  const abort = () => killProcessTree(processHandle.pid, "SIGKILL", false);
  signal.addEventListener("abort", abort, { once: true });
  if (signal.aborted) abort();
  try {
    const [stdout, stderr, code] = await Promise.all([
      bounded(processHandle.stdout, 1_000_000),
      bounded(processHandle.stderr, 8192),
      processHandle.exited,
    ]);
    signal.throwIfAborted();
    if (code !== 0) {
      let message = stderr.trim();
      try {
        message = WorkerError.parse(JSON.parse(stdout)).error;
      } catch {
        // pip and venv write plain stderr.
      }
      throw new Error(message || "The speech engine exited with an error.");
    }
    return stdout;
  } finally {
    signal.removeEventListener("abort", abort);
  }
}

export function speechCommand(action: "check" | "prepare" | "serve", voice: string): string[] {
  return [runtimePython(), "-u", "-c", worker, action, "--home", voiceHome(), "--voice", voice];
}

async function invoke(action: "check" | "prepare", voice: string, signal: AbortSignal) {
  return SetupResult.parse(JSON.parse(await run(speechCommand(action, voice), signal)));
}

export async function checkSpeech(voice: string, signal: AbortSignal): Promise<SpeechSetup> {
  if (!existsSync(runtimePython()))
    return { ready: false, message: "The speech engine is not installed." };
  return invoke("check", voice, signal);
}

function isWindowsStorePythonStub(path: string): boolean {
  return path.replaceAll("\\", "/").toLowerCase().includes("/microsoft/windowsapps/");
}

/** Resolves a real Python interpreter on Windows when the default `python3` is missing or a Store stub. */
export function resolvePythonCommand(
  configured: string,
  options: {
    platform?: NodeJS.Platform;
    which?: (name: string) => string | null;
  } = {},
): string[] {
  const platform = options.platform ?? process.platform;
  if (platform !== "win32" || configured !== "python3") return [configured];
  const which = options.which ?? ((name: string) => Bun.which(name));
  const candidates: Array<{ name: string; args: string[] }> = [
    { name: "python3", args: [] },
    { name: "python", args: [] },
    { name: "py", args: ["-3"] },
  ];
  for (const candidate of candidates) {
    const resolved = which(candidate.name);
    if (resolved && !isWindowsStorePythonStub(resolved)) {
      return [resolved, ...candidate.args];
    }
  }
  return [configured];
}

/** Installs the engine into its own Python environment and downloads the model once. */
export async function prepareSpeech(
  python: string,
  voice: string,
  signal: AbortSignal,
): Promise<SpeechSetup> {
  await mkdir(join(voiceHome(), "runtimes"), { recursive: true });
  if (!existsSync(runtimePython())) {
    try {
      await run([...resolvePythonCommand(python), "-m", "venv", runtimeDir()], signal);
    } catch (error) {
      await rm(runtimeDir(), { recursive: true, force: true });
      throw error;
    }
  }
  await run(
    [
      runtimePython(),
      "-m",
      "pip",
      "install",
      "--disable-pip-version-check",
      "--prefer-binary",
      PACKAGE,
    ],
    signal,
  );
  return invoke("prepare", voice, signal);
}
