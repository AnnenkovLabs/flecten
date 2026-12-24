import { z } from "zod";
import { defaultSpeech } from "../../config/voice";
import { killProcessTree } from "../../terminal/process-tree";
import { abortable } from "../../util/abort";
import { Mutex } from "../../util/mutex";
import { pythonEnv, speechCommand } from "./synthesis";
import { MAX_WAV_BYTES } from "./wav";

const IDLE_MS = 10 * 60_000;
const MAX_HEADER_BYTES = 1_000_000;
const Reply = z.union([
  z.object({ error: z.string().max(8192) }),
  z.object({ ready: z.literal(true) }),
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
    };

class Pipe {
  readonly #reader: ReadableStreamDefaultReader<Uint8Array>;
  #buffer: Buffer = Buffer.alloc(0);

  constructor(stdout: ReadableStream<Uint8Array>) {
    this.#reader = stdout.getReader();
  }

  async #fill() {
    if (this.#buffer.length > 0) return;
    const { value, done } = await this.#reader.read();
    if (done) throw new Error("The speech engine exited before replying.");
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
      if (size > MAX_HEADER_BYTES) throw new Error("Speech engine reply header is too large.");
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
      windowsHide: true,
    });
    this.#stdout = new Pipe(this.#process.stdout);
    this.exited = this.#process.exited;
  }

  kill() {
    if (this.#process.exitCode === null && this.#process.signalCode === null)
      killProcessTree(this.#process.pid, "SIGKILL", false);
  }

  async send(request: Request, signal: AbortSignal) {
    const abort = () => this.kill();
    signal.addEventListener("abort", abort, { once: true });
    try {
      signal.throwIfAborted();
      const { stdin } = this.#process;
      stdin.write(`${JSON.stringify(request)}\n`);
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

/** One synthesis process: it keeps the model loaded between answers and stops when unused. */
export class SpeechProcess {
  #mutex = new Mutex();
  #worker?: Worker | undefined;
  #idle?: ReturnType<typeof setTimeout> | undefined;
  #generation = new AbortController();

  reset() {
    this.#generation.abort();
    this.#generation = new AbortController();
    // A request of the killed process still settles on its own queue.
    this.#mutex = new Mutex();
    clearTimeout(this.#idle);
    this.#worker?.kill();
    this.#worker = undefined;
  }

  async request(request: Request, signal: AbortSignal) {
    const generation = this.#generation.signal;
    const current = AbortSignal.any([signal, generation]);
    // The running job waits for the killed process. A queued job can be dropped immediately.
    const queued = new AbortController();
    const drop = () => queued.abort(current.reason);
    current.addEventListener("abort", drop, { once: true });
    try {
      const reply = await abortable(
        this.#mutex.run(async () => {
          current.removeEventListener("abort", drop);
          current.throwIfAborted();
          clearTimeout(this.#idle);
          try {
            this.#worker ??= this.#start();
            return await this.#worker.send(request, current);
          } finally {
            if (!generation.aborted) {
              this.#idle = setTimeout(() => this.#worker?.kill(), IDLE_MS);
              this.#idle.unref();
            }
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

  #start(): Worker {
    const worker = new Worker(speechCommand("serve", defaultSpeech.voice));
    void worker.exited.then(() => {
      if (this.#worker === worker) this.#worker = undefined;
    });
    return worker;
  }
}
