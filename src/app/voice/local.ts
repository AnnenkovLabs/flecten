import { cpus, totalmem } from "node:os";
import { delimiter } from "node:path";
import { z } from "zod";
import { runtimeCommand } from "../../daemon/runtime-process";
import { killProcessTree } from "../../terminal/process-tree";
import { engineDir, modelPath } from "./install";
import type { Computer, VoiceModel } from "./models";

const Transcript = z.object({ text: z.string().max(200_000) });
const HostError = z.object({ error: z.string().max(8192) });
const DeviceList = z.object({
  devices: z
    .array(
      z.object({
        name: z.string().max(500),
        kind: z.string().max(100),
        memory: z.number().nonnegative(),
        type: z.number().int(),
      }),
    )
    .max(64),
});
/** ggml device types. */
const CPU = 0;
const GPU = 1;
const INTEGRATED_GPU = 2;
/** A recording is at most 90 s; a preloaded model waits a little longer than that. */
const PRELOAD_MS = 100_000;
const MAX_REPLY = 1_000_000;

/** The host prints one JSON line per answer; a driver may print lines of its own between them. */
async function* messages(stdout: ReadableStream<Uint8Array>): AsyncGenerator<unknown> {
  const decoder = new TextDecoder();
  let text = "";
  for await (const chunk of stdout) {
    text += decoder.decode(chunk, { stream: true });
    if (text.length > MAX_REPLY) throw new Error("The speech engine answered with too much text.");
    const lines = text.split("\n");
    text = lines.pop() ?? "";
    for (const line of lines) {
      try {
        yield JSON.parse(line);
      } catch {
        // Not an answer.
      }
    }
  }
}

function startHost(command: readonly string[], args: string[], cpuOnly: boolean) {
  const engine = engineDir();
  // Windows finds the ggml libraries through PATH, whose variable it may spell `Path`.
  const path = Object.keys(process.env).find((key) => key.toUpperCase() === "PATH") ?? "PATH";
  const child = Bun.spawn({
    cmd: [...command, engine, ...args],
    cwd: engine,
    env: {
      ...process.env,
      [path]: `${engine}${delimiter}${process.env[path] ?? ""}`,
      // Compiled programs stay out of the cache that every game and window competes for.
      __GL_SHADER_DISK_CACHE_PATH: engine,
      __GL_SHADER_DISK_CACHE_SKIP_CLEANUP: "1",
      MESA_SHADER_CACHE_DIR: engine,
      // Never opens the GPU driver.
      ...(cpuOnly ? { TRANSCRIBE_BACKENDS: "cpu" } : {}),
    },
    stdin: "pipe",
    stdout: "pipe",
    stderr: "ignore",
    windowsHide: true,
  });
  const answers = messages(child.stdout);
  const running = () => child.exitCode === null && child.signalCode === null;
  const kill = () => {
    if (running()) killProcessTree(child.pid, "SIGKILL", false);
  };
  return {
    running,
    kill,
    /** The next answer. With `more` the host stays for another recording. */
    async ask(signal: AbortSignal, audio?: Uint8Array, more = false): Promise<unknown> {
      signal.addEventListener("abort", kill, { once: true });
      if (signal.aborted) kill();
      try {
        try {
          if (audio) {
            const size = Buffer.alloc(4);
            size.writeUInt32LE(audio.byteLength);
            child.stdin.write(size);
            child.stdin.write(audio);
          }
          await (more ? child.stdin.flush() : child.stdin.end());
        } catch {
          // A host that already failed closed its input; its output says why.
        }
        const { value } = await answers.next();
        if (!more) await child.exited;
        signal.throwIfAborted();
        const failure = HostError.safeParse(value).data?.error;
        if (value === undefined || failure) {
          throw new Error(failure ?? "The speech engine stopped unexpectedly.");
        }
        return value;
      } finally {
        signal.removeEventListener("abort", kill);
      }
    },
  };
}

/** Recognition processes: one per recording, loaded ahead of it and kept while the user talks. */
export function localSpeech(command: readonly string[] = [...runtimeCommand(), "--voice-host"]) {
  let waiting:
    | { key: string; host: ReturnType<typeof startHost>; timer: ReturnType<typeof setTimeout> }
    | undefined;
  const keyOf = (model: VoiceModel, language: string) => `${model.id} ${language}`;
  const start = (model: VoiceModel, language: string, cpuOnly = false) =>
    startHost(command, [modelPath(model), language], cpuOnly);
  const take = () => {
    const taken = waiting;
    waiting = undefined;
    clearTimeout(taken?.timer);
    return taken;
  };
  const keep = (key: string, host: ReturnType<typeof startHost>) => {
    const timer = setTimeout(() => take()?.host.kill(), PRELOAD_MS);
    timer.unref();
    waiting = { key, host, timer };
  };
  /** The waiting host when it fits, otherwise a new one. */
  const claim = (model: VoiceModel, language: string) => {
    const previous = take();
    if (previous?.key === keyOf(model, language) && previous.host.running()) return previous.host;
    previous?.host.kill();
    return start(model, language);
  };

  return {
    preload(model: VoiceModel, language: string): void {
      keep(keyOf(model, language), claim(model, language));
    },
    /** With `live` the model stays loaded for the next part of the same recording. */
    async transcribe(
      model: VoiceModel,
      language: string,
      wav: Uint8Array,
      signal: AbortSignal,
      live = false,
    ): Promise<string> {
      signal.throwIfAborted();
      let host = claim(model, language);
      let answer: unknown;
      try {
        answer = await host.ask(signal, wav, live);
      } catch (error) {
        host.kill();
        signal.throwIfAborted();
        // A game may hold the whole card, or its driver may fail: the processor still works.
        host = start(model, language, true);
        answer = await host.ask(signal, wav, live).catch(() => {
          host.kill();
          throw error;
        });
      }
      if (live) keep(keyOf(model, language), host);
      return Transcript.parse(answer).text;
    },
    /** Best effort: a card that fails here fails in `transcribe` too, which has the processor. */
    async warmUp(model: VoiceModel, signal: AbortSignal): Promise<void> {
      signal.throwIfAborted();
      await start(model, "warm-up")
        .ask(signal)
        .catch(() => signal.throwIfAborted());
    },
    /** What `speedOn` needs to know about this computer, and the name to show for it. */
    async devices(signal: AbortSignal): Promise<Computer & { device: string }> {
      signal.throwIfAborted();
      const list = async (cpuOnly: boolean) =>
        DeviceList.parse(await startHost(command, [], cpuOnly).ask(signal));
      // A broken graphics driver can end the process; the processor still works then.
      const { devices } = await list(false).catch(() => list(true));
      const gpu = devices.find(({ type }) => type === GPU || type === INTEGRATED_GPU);
      // Apple GPUs share the whole memory and are as fast as a discrete card.
      const metal = gpu?.kind === "metal";
      const cpu = devices.find(({ type }) => type === CPU);
      return {
        device: gpu?.name ?? cpu?.name ?? cpus()[0]?.model ?? "CPU",
        memory: totalmem(),
        ...(gpu
          ? {
              gpu: {
                name: gpu.name,
                memory: metal ? totalmem() : gpu.memory,
                integrated: !metal && gpu.type === INTEGRATED_GPU,
              },
            }
          : {}),
      };
    },
    dispose(): void {
      take()?.host.kill();
    },
  };
}
export type LocalSpeech = ReturnType<typeof localSpeech>;
