import { z } from "zod";
import type { LocalSpeechEngine, LocalVoiceOptions } from "../../config/voice";
import { killProcessTree } from "../../terminal/process-tree";
import { abortable } from "../../util/abort";
import { Mutex } from "../../util/mutex";
import { localCommand, pythonEnv } from "./local";
import { MAX_WAV_BYTES } from "./wav";

const IDLE_MS = 10 * 60_000;
const MAX_HEADER_BYTES = 1_000_000;
const Reply = z.union([
  z.object({ error: z.string().max(8192) }),
  z.object({ ready: z.literal(true) }),
  z.object({ text: z.string().max(200_000) }),
  z.object({ bytes: z.number().int().positive().max(MAX_WAV_BYTES) }),
]);

type Request =
  | { type: "warm" }
  | {
      type: "speak";
      text: string;
      language: string;
      voice: string;
      speed: number;
      maxBytes: number;
    }
  | { type: "transcribe"; language: string; terms?: string[]; live?: boolean };

class Pipe {
  readonly #reader: ReadableStreamDefaultReader<Uint8Array>;
  #buffer: Buffer = Buffer.alloc(0);

  constructor(stdout: ReadableStream<Uint8Array>) {
    this.#reader = stdout.getReader();
  }

  async #fill() {
    if (this.#buffer.length > 0) return;
    const { value, done } = await this.#reader.read();
    if (done) throw new Error("Local speech engine exited before replying.");
    this.#buffer = Buffer.from(value.buffer, value.byteOffset, value.byteLength);
  }

  async header() {
    const chunks: Buffer[] = [];
    let size = 0;
    while (true) {
      await this.#fill();
      const newline = this.#buffer.indexOf(10);
      const end = newline < 0 ? this.#buffer.length : newline;
      size += end;
      if (size > MAX_HEADER_BYTES) throw new Error("Local speech response header is too large.");
      chunks.push(this.#buffer.subarray(0, end));
      this.#buffer = this.#buffer.subarray(end + Number(newline >= 0));
      if (newline >= 0) return Reply.parse(JSON.parse(Buffer.concat(chunks).toString("utf8")));
    }
  }

  async audio(size: number) {
    const result = Buffer.alloc(size);
    let offset = 0;
    while (offset < size) {
      await this.#fill();
      const length = Math.min(size - offset, this.#buffer.length);
      offset += this.#buffer.copy(result, offset, 0, length);
      this.#buffer = this.#buffer.subarray(length);
    }
    return result;
  }
}

class Worker {
  readonly #process: Bun.Subprocess<"pipe", "pipe", "ignore">;
  readonly #stdout: Pipe;
  readonly exited: Promise<number>;

  constructor(cmd: string[]) {
    this.#process = Bun.spawn({
      cmd,
      stdin: "pipe",
      stdout: "pipe",
      stderr: "ignore",
      env: { ...process.env, ...pythonEnv },
    });
    this.#stdout = new Pipe(this.#process.stdout);
    this.exited = this.#process.exited;
  }

  kill() {
    if (this.#process.exitCode === null && this.#process.signalCode === null)
      killProcessTree(this.#process.pid, "SIGKILL", false);
  }

  async send(request: Request, audio: Uint8Array | undefined, signal: AbortSignal) {
    const abort = () => this.kill();
    signal.addEventListener("abort", abort, { once: true });
    try {
      signal.throwIfAborted();
      const { stdin } = this.#process;
      stdin.write(`${JSON.stringify({ ...request, bytes: audio?.length ?? 0 })}\n`);
      if (audio) stdin.write(audio);
      await stdin.flush();
      const header = await this.#stdout.header();
      const result = "bytes" in header ? await this.#stdout.audio(header.bytes) : header;
      signal.throwIfAborted();
      return result;
    } catch (error) {
      this.kill();
      await this.exited;
      signal.throwIfAborted();
      throw error;
    } finally {
      signal.removeEventListener("abort", abort);
    }
  }
}

interface Slot {
  mutex: Mutex;
  worker?: Worker;
  idle?: ReturnType<typeof setTimeout>;
}

export class LocalVoiceProcesses {
  readonly #slots = new Map<string, Slot>();
  #generation = new AbortController();

  reset() {
    this.#generation.abort();
    this.#generation = new AbortController();
    for (const slot of this.#slots.values()) {
      clearTimeout(slot.idle);
      slot.worker?.kill();
    }
    this.#slots.clear();
  }

  async request(
    engine: LocalSpeechEngine,
    model: string,
    options: LocalVoiceOptions,
    request: Request,
    signal: AbortSignal,
    audio?: Uint8Array,
  ) {
    const current = AbortSignal.any([signal, this.#generation.signal]);
    const cmd = localCommand("serve", engine, options, model);
    const key = JSON.stringify([
      cmd[0],
      engine,
      model,
      engine === "faster-whisper" ? options.device : "cpu",
    ]);
    const slot = this.#slots.get(key) ?? { mutex: new Mutex() };
    this.#slots.set(key, slot);
    // The running job waits for the killed process. A queued job can be dropped immediately.
    const queued = new AbortController();
    const drop = () => queued.abort(current.reason);
    current.addEventListener("abort", drop, { once: true });
    try {
      const reply = await abortable(
        slot.mutex.run(async () => {
          current.removeEventListener("abort", drop);
          current.throwIfAborted();
          clearTimeout(slot.idle);
          try {
            let worker = slot.worker;
            if (!worker) {
              worker = new Worker(cmd);
              slot.worker = worker;
              void worker.exited.then(() => {
                if (slot.worker === worker) delete slot.worker;
              });
            }
            return await worker.send(request, audio, current);
          } finally {
            if (this.#slots.get(key) === slot)
              slot.idle = setTimeout(() => {
                slot.worker?.kill();
                this.#slots.delete(key);
              }, IDLE_MS).unref();
          }
        }),
        queued.signal,
      );
      if ("error" in reply) throw new Error(reply.error);
      return reply;
    } finally {
      current.removeEventListener("abort", drop);
    }
  }
}
