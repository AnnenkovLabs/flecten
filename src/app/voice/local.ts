import { existsSync } from "node:fs";
import { mkdir, rm } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { productEnv } from "../../../shared/environment.cjs";
import {
  type LocalSpeechEngine,
  type LocalVoiceEngine,
  type LocalVoiceOptions,
  VoskModelSchema,
  WhisperModelSchema,
} from "../../config/voice";
import { killProcessTree } from "../../terminal/process-tree";
import worker from "./worker.py" with { type: "text" };

const SetupResult = z.object({ ready: z.boolean(), message: z.string().max(8192) });
const WorkerError = z.object({ error: z.string().max(8192) });
const PACKAGES = {
  "faster-whisper": "faster-whisper==1.2.1",
  vosk: "vosk==0.3.45",
  supertonic: "supertonic==1.3.1",
};

export const SUPER_TONIC_MODEL = "supertonic-3";
export const pythonEnv = {
  PYTHONUNBUFFERED: "1",
  PYTHONUTF8: "1",
  PYTHONIOENCODING: "utf-8",
  HF_HUB_DISABLE_TELEMETRY: "1",
};

export function localVoiceHome(): string {
  const explicit = productEnv("VOICE_HOME")?.trim();
  if (explicit) return explicit;
  const cache =
    process.platform === "win32"
      ? process.env.LOCALAPPDATA?.trim() || homedir()
      : process.platform === "darwin"
        ? join(homedir(), "Library", "Caches")
        : process.env.XDG_CACHE_HOME?.trim() || join(homedir(), ".cache");
  const preferred = join(cache, "flecten", "voice");
  const legacy = join(cache, "liquid-harness", "voice");
  return !existsSync(preferred) && existsSync(legacy) ? legacy : preferred;
}

function pythonFor(engine: LocalSpeechEngine): string {
  return join(
    localVoiceHome(),
    "runtimes",
    engine,
    process.platform === "win32" ? "Scripts/python.exe" : "bin/python",
  );
}

export function localModel(engine: LocalVoiceEngine, options: LocalVoiceOptions): string {
  return engine === "faster-whisper" ? options.whisperModel : options.voskModel;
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
  let processHandle: Bun.Subprocess<"pipe", "pipe", "pipe">;
  try {
    processHandle = Bun.spawn({
      cmd,
      stdin: "pipe",
      stdout: "pipe",
      stderr: "pipe",
      env: { ...process.env, ...pythonEnv },
    });
  } catch {
    throw new Error("Python not found. Set a Python 3.9+ binary in Voice settings.");
  }
  const abort = () => killProcessTree(processHandle.pid, "SIGKILL", false);
  signal.addEventListener("abort", abort, { once: true });
  if (signal.aborted) abort();
  const streams = Promise.all([
    bounded(processHandle.stdout, 1_000_000),
    bounded(processHandle.stderr, 8192),
    processHandle.exited,
  ]);
  try {
    await processHandle.stdin.end();
    const [stdout, stderr, code] = await streams;
    signal.throwIfAborted();
    if (code !== 0) {
      let message = stderr.trim();
      try {
        message = WorkerError.parse(JSON.parse(stdout)).error;
      } catch {
        /* pip and venv write plain stderr. */
      }
      throw new Error(message || "Local speech engine exited with an error.");
    }
    return stdout;
  } catch (error) {
    if (processHandle.exitCode === null) abort();
    await streams.catch(() => undefined);
    signal.throwIfAborted();
    throw error;
  } finally {
    signal.removeEventListener("abort", abort);
  }
}

export function localCommand(
  action: "check" | "prepare" | "serve",
  engine: LocalSpeechEngine,
  options: LocalVoiceOptions,
  model = engine === "supertonic" ? SUPER_TONIC_MODEL : localModel(engine, options),
  voice = "F1",
): string[] {
  if (engine !== "supertonic")
    (engine === "faster-whisper" ? WhisperModelSchema : VoskModelSchema).parse(model);
  return [
    pythonFor(engine),
    "-u",
    "-c",
    worker,
    action,
    "--engine",
    engine,
    "--model",
    model,
    "--home",
    localVoiceHome(),
    "--device",
    engine === "faster-whisper" ? options.device : "cpu",
    "--voice",
    voice,
  ];
}

async function invoke(
  action: "check" | "prepare",
  engine: LocalSpeechEngine,
  options: LocalVoiceOptions,
  signal: AbortSignal,
  voice?: string,
) {
  const output = await run(localCommand(action, engine, options, undefined, voice), signal);
  return SetupResult.parse(JSON.parse(output));
}

export async function checkLocalVoice(
  engine: LocalSpeechEngine,
  options: LocalVoiceOptions,
  signal: AbortSignal,
  voice?: string,
) {
  if (!existsSync(pythonFor(engine)))
    return { ready: false, message: 'Engine not installed. Click "Install engine and model".' };
  return invoke("check", engine, options, signal, voice);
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

export async function prepareLocalVoice(
  engine: LocalSpeechEngine,
  options: LocalVoiceOptions,
  signal: AbortSignal,
  voice?: string,
) {
  const runtime = join(localVoiceHome(), "runtimes", engine);
  await mkdir(join(localVoiceHome(), "runtimes"), { recursive: true });
  if (!existsSync(pythonFor(engine))) {
    try {
      await run([...resolvePythonCommand(options.python), "-m", "venv", runtime], signal);
    } catch (error) {
      await rm(runtime, { recursive: true, force: true });
      throw error;
    }
  }
  await run(
    [
      pythonFor(engine),
      "-m",
      "pip",
      "install",
      "--disable-pip-version-check",
      "--prefer-binary",
      PACKAGES[engine],
      ...(engine === "faster-whisper" && options.device === "cuda"
        ? ["nvidia-cublas-cu12", "nvidia-cudnn-cu12==9.*"]
        : []),
    ],
    signal,
  );
  return invoke("prepare", engine, options, signal, voice);
}
