import { execFile } from "node:child_process";
import { existsSync, statSync } from "node:fs";
import { mkdir, mkdtemp, open, rename, rm, statfs } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { promisify } from "node:util";
import { productEnv } from "../../../shared/environment.cjs";
import type { VoiceModel } from "./models";

export const ENGINE_VERSION = "0.6.0";
const ENGINE_BASE = `https://github.com/handy-computer/transcribe.cpp/releases/download/v${ENGINE_VERSION}`;
const MODEL_BASE = "https://huggingface.co";
const STALL_MS = 60_000;

type Pins = Readonly<Record<string, { name: string; bytes: number; sha256: string }>>;

export const ENGINE_PINS: Pins = {
  "linux-x64": {
    name: "linux-x86_64-cpu-vulkan",
    bytes: 22614272,
    sha256: "6c5825c73f98f7413c66450fabb31e9c3213434f9491356aa78e09ea8964da6d",
  },
  "linux-arm64": {
    name: "linux-aarch64-cpu-vulkan",
    bytes: 18271700,
    sha256: "22f68478b923c78cb3a9bd2e7a014dc3f978397db81cffc379d47c53299184f4",
  },
  "darwin-arm64": {
    name: "macos-arm64-metal",
    bytes: 2823711,
    sha256: "fd0449374270bf29e38669dbb503d9ab646b0ee6f04a6fff208f2e76c41bde2a",
  },
  "darwin-x64": {
    name: "macos-x86_64-cpu",
    bytes: 1913238,
    sha256: "0b5382a82b973c6d2bed58a6fb309af0eb863fc3296a220d5f548dc2c7c3967f",
  },
  "win32-x64": {
    name: "windows-x86_64-cpu-vulkan",
    bytes: 18044508,
    sha256: "d30604227513b5b6545544940806379b5d4e2349efd47265d4db6611cdab453f",
  },
};

export function voiceHome(): string {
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

export function engineDir(): string {
  return join(voiceHome(), "runtimes", `transcribe-${ENGINE_VERSION}`);
}

export function libraryName(): string {
  if (process.platform === "win32") return "transcribe.dll";
  return process.platform === "darwin" ? "libtranscribe.dylib" : "libtranscribe.so";
}

export function engineInstalled(): boolean {
  return existsSync(join(engineDir(), libraryName()));
}

export function modelPath(model: VoiceModel): string {
  return join(voiceHome(), "models", "transcribe", model.file);
}

function sizeOf(path: string): number | undefined {
  return statSync(path, { throwIfNoEntry: false })?.size;
}

export function modelInstalled(model: VoiceModel): boolean {
  return sizeOf(modelPath(model)) === model.bytes;
}

/**
 * Downloads a pinned file, continuing the `.part` an earlier attempt left.
 * ponytail: two workspaces downloading one file at once spoil the part, and the hash rejects it.
 * Move setup to the daemon if that happens in practice.
 */
export async function download(
  url: string,
  path: string,
  bytes: number,
  sha256: string,
  signal: AbortSignal,
  progress: (received: number) => void,
): Promise<void> {
  if (sizeOf(path) === bytes) return;
  await mkdir(dirname(path), { recursive: true });
  const part = `${path}.part`;
  let received = sizeOf(part) ?? 0;
  if (received > bytes) {
    await rm(part);
    received = 0;
  }
  const disk = await statfs(dirname(path));
  const missing = bytes - received - disk.bavail * disk.bsize;
  if (missing > 0) {
    throw new Error(`Not enough disk space: ${Math.ceil(missing / 1_000_000)} MB more needed.`);
  }
  let hasher = new Bun.CryptoHasher("sha256");
  if (received > 0) {
    for await (const chunk of Bun.file(part).stream()) {
      signal.throwIfAborted();
      hasher.update(chunk);
    }
  }

  const stall = new AbortController();
  const timer = setTimeout(() => stall.abort(), STALL_MS);
  const combined = AbortSignal.any([signal, stall.signal]);
  const request = () =>
    fetch(url, {
      headers: received > 0 ? { range: `bytes=${received}-` } : {},
      signal: combined,
    });
  try {
    let response = await request();
    if (response.status === 416 && received > 0) {
      await rm(part);
      received = 0;
      response = await request();
    }
    if (!response.ok || !response.body) {
      throw new Error(`The download failed (${response.status}). Try again.`);
    }
    if (response.status !== 206) received = 0;
    if (received === 0) hasher = new Bun.CryptoHasher("sha256");
    const file = await open(part, received > 0 ? "a" : "w");
    try {
      let reported = 0;
      for await (const chunk of response.body) {
        combined.throwIfAborted();
        timer.refresh();
        hasher.update(chunk);
        await file.writeFile(chunk);
        received += chunk.byteLength;
        if (received > bytes) break;
        if (Date.now() - reported >= 200) {
          reported = Date.now();
          progress(received);
        }
      }
    } finally {
      await file.close();
    }
  } catch (error) {
    signal.throwIfAborted();
    if (stall.signal.aborted) {
      throw new Error("The download stalled. Try again to continue it.");
    }
    throw error;
  } finally {
    clearTimeout(timer);
  }
  signal.throwIfAborted();
  // A connection that closed early leaves a good beginning to continue from.
  if (received < bytes) throw new Error("The download was interrupted. Try again to continue it.");
  if (received !== bytes || hasher.digest("hex") !== sha256) {
    await rm(part, { force: true });
    throw new Error("The downloaded file is damaged. Try again.");
  }
  await rename(part, path);
}

const run = promisify(execFile);

export async function installEngine(
  signal: AbortSignal,
  progress: (received: number, total: number) => void,
  base = ENGINE_BASE,
  pins: Pins = ENGINE_PINS,
): Promise<void> {
  if (engineInstalled()) return;
  const pin = pins[`${process.platform}-${process.arch}`];
  if (!pin) throw new Error("Local speech recognition is not available for this system.");
  const runtimes = dirname(engineDir());
  const asset = `transcribe-native-${ENGINE_VERSION}-${pin.name}.tar.gz`;
  const archive = join(runtimes, asset);
  await download(`${base}/${asset}`, archive, pin.bytes, pin.sha256, signal, (received) =>
    progress(received, pin.bytes),
  );
  const staging = await mkdtemp(join(runtimes, ".extract-"));
  try {
    await run("tar", ["-xzf", archive, "-C", staging], { signal });
    signal.throwIfAborted();
    await rm(engineDir(), { recursive: true, force: true });
    await rename(join(staging, `transcribe-native-${pin.name}`), engineDir());
    await rm(archive, { force: true });
  } finally {
    await rm(staging, { recursive: true, force: true });
  }
}

export async function installModel(
  model: VoiceModel,
  signal: AbortSignal,
  progress: (received: number) => void,
  base = MODEL_BASE,
): Promise<void> {
  const url = `${base}/${model.repo}/resolve/${model.revision}/${model.file}`;
  await download(url, modelPath(model), model.bytes, model.sha256, signal, progress);
}
