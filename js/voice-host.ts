import { CString, dlopen, type Pointer, ptr } from "bun:ffi";
import { availableParallelism, cpus, totalmem } from "node:os";
import { join } from "node:path";

/** The pinned transcribe.cpp, which the core installs. */
const ENGINE_VERSION = "0.6.0";
const MAX_WAV_BYTES = 2_900_044;
const SAMPLE_RATE = 16_000;
const STRUCT_BYTES = 512;
/** ggml device types 1 and 2 are graphics cards. */
const CPU = 0;
/**
 * The library takes 8 threads, which wait for each other when builds and agents keep the cores
 * busy. Next to a graphics card the processor only takes tiny steps: there one thread answers in
 * 1 s where four took up to 12 s.
 */
const threads = (onCard: boolean) => (onCard ? 1 : Math.min(4, availableParallelism()));
/**
 * A graphics driver compiles programs by the length of the audio, up to 30 s for each, and speech
 * has a new length every time. Silence fills it up to one of these, which the warm-up has compiled.
 */
const SECONDS = [2, 4, 6, 8, 12, 16, 20, 30, 45, 60, 90];
/** The model ran out of room or repeated itself; the words before that are still an answer. */
const CUT_SHORT = new Set([18, 19]);
const NOT_WAV = "Local speech recognition requires 16 kHz mono PCM16 WAV.";
const TOO_LONG = "Recording exceeds 90 seconds.";

function libraryName(): string {
  if (process.platform === "win32") return "transcribe.dll";
  return process.platform === "darwin" ? "libtranscribe.dylib" : "libtranscribe.so";
}

/** Every buffer whose address the library receives stays referenced while it may read it. */
const held: ArrayBufferView[] = [];
function address(buffer: NodeJS.TypedArray): Pointer {
  held.push(buffer);
  return ptr(buffer);
}
const cstring = (text: string) => address(Buffer.from(`${text}\0`));

function samplesOf(wav: Buffer): Float32Array {
  if (wav.length > MAX_WAV_BYTES) throw new Error(TOO_LONG);
  if (wav.toString("latin1", 0, 4) !== "RIFF" || wav.toString("latin1", 8, 12) !== "WAVE") {
    throw new Error(NOT_WAV);
  }
  let pcm = false;
  for (let at = 12; at + 8 <= wav.length; ) {
    const id = wav.toString("latin1", at, at + 4);
    const size = wav.readUInt32LE(at + 4);
    const body = wav.subarray(at + 8, at + 8 + size);
    if (id === "fmt " && body.length >= 16) {
      pcm =
        body.readUInt16LE(0) === 1 &&
        body.readUInt16LE(2) === 1 &&
        body.readUInt32LE(4) === SAMPLE_RATE &&
        body.readUInt16LE(14) === 16;
    }
    if (id === "data") {
      if (!pcm) break;
      const frames = Math.floor(body.length / 2);
      if (frames > 90 * SAMPLE_RATE) throw new Error(TOO_LONG);
      return Float32Array.from({ length: frames }, (_, i) => body.readInt16LE(i * 2) / 32768);
    }
    at += 8 + size + (size % 2);
  }
  throw new Error(NOT_WAV);
}

function filled(samples: Float32Array): Float32Array {
  const seconds = SECONDS.find((length) => samples.length <= length * SAMPLE_RATE) ?? 90;
  const result = new Float32Array(seconds * SAMPLE_RATE);
  result.set(samples);
  return result;
}

/** The C API of transcribe.cpp; struct offsets follow `transcribe.h` of the pinned version. */
function engine(dir: string) {
  const { symbols: lib } = dlopen(join(dir, libraryName()), {
    transcribe_version: { args: [], returns: "cstring" },
    transcribe_status_string: { args: ["i32"], returns: "cstring" },
    transcribe_init_backends: { args: ["ptr"], returns: "i32" },
    transcribe_device_count: { args: [], returns: "i32" },
    transcribe_device_get: { args: ["i32"], returns: "ptr" },
    transcribe_device_info_init: { args: ["ptr"], returns: "void" },
    transcribe_device_get_info: { args: ["ptr", "ptr"], returns: "i32" },
    transcribe_model_load_params_init: { args: ["ptr"], returns: "void" },
    transcribe_model_load_file: { args: ["ptr", "ptr", "ptr"], returns: "i32" },
    transcribe_session_params_init: { args: ["ptr"], returns: "void" },
    transcribe_session_init: { args: ["ptr", "ptr", "ptr"], returns: "i32" },
    transcribe_run_params_init: { args: ["ptr"], returns: "void" },
    transcribe_run: { args: ["ptr", "ptr", "i32", "ptr"], returns: "i32" },
    transcribe_full_text: { args: ["ptr"], returns: "cstring" },
  });
  if (String(lib.transcribe_version()) !== ENGINE_VERSION) {
    throw new Error(`The speech engine is not version ${ENGINE_VERSION}.`);
  }
  const ok = (status: number) => {
    if (status !== 0) {
      throw new Error(`The speech engine failed: ${lib.transcribe_status_string(status)}.`);
    }
  };
  ok(lib.transcribe_init_backends(cstring(dir)));

  const devices = () =>
    Array.from({ length: lib.transcribe_device_count() }, (_, index) => {
      const info = Buffer.alloc(STRUCT_BYTES);
      const out = address(info);
      lib.transcribe_device_info_init(out);
      ok(lib.transcribe_device_get_info(lib.transcribe_device_get(index), out));
      const text = (offset: number) => {
        const at = Number(info.readBigUInt64LE(offset));
        return at ? new CString(at as Pointer).toString() : "";
      };
      return {
        name: text(16) || text(8),
        kind: text(24),
        memory: Number(info.readBigUInt64LE(40)),
        type: info.readInt32LE(56),
      };
    });

  return {
    devices,
    load(path: string) {
      const params = address(Buffer.alloc(STRUCT_BYTES));
      lib.transcribe_model_load_params_init(params);
      const out = new BigUint64Array(1);
      ok(lib.transcribe_model_load_file(cstring(path), params, address(out)));
      const model = Number(out[0]) as Pointer;
      const options = Buffer.alloc(STRUCT_BYTES);
      const optionsAt = address(options);
      lib.transcribe_session_params_init(optionsAt);
      options.writeInt32LE(threads(devices().some(({ type }) => type !== CPU)), 8);
      ok(lib.transcribe_session_init(model, optionsAt, address(out)));
      const session = Number(out[0]) as Pointer;

      return (samples: Float32Array, language: string): string => {
        const before = held.length;
        const run = Buffer.alloc(STRUCT_BYTES);
        const runAt = address(run);
        lib.transcribe_run_params_init(runAt);
        run.writeInt32LE(0, 12); // timestamps: none
        if (language !== "auto") run.writeBigUInt64LE(BigInt(cstring(language)), 32);
        const status = lib.transcribe_run(session, address(samples), samples.length, runAt);
        if (!CUT_SHORT.has(status)) ok(status);
        held.length = before;
        return String(lib.transcribe_full_text(session)).trim();
      };
    },
  };
}

/** Recordings from stdin, each after its length as four little-endian bytes. */
async function* recordings(): AsyncGenerator<Buffer> {
  let buffered = Buffer.alloc(0);
  for await (const chunk of Bun.stdin.stream()) {
    buffered = Buffer.concat([buffered, chunk]);
    while (buffered.length >= 4) {
      const size = buffered.readUInt32LE(0);
      if (size > MAX_WAV_BYTES) throw new Error(TOO_LONG);
      if (buffered.length < 4 + size) break;
      yield buffered.subarray(4, 4 + size);
      buffered = Buffer.from(buffered.subarray(4 + size));
    }
  }
}

async function* answers([dir = "", model, language = "auto"]: string[]) {
  const speech = engine(dir);
  if (!model) {
    yield { devices: speech.devices(), memory: totalmem(), cpu: cpus()[0]?.model ?? "CPU" };
    return;
  }
  const transcribe = speech.load(model);
  if (language === "warm-up") {
    for (const seconds of SECONDS) {
      transcribe(new Float32Array(seconds * SAMPLE_RATE), "auto");
    }
    yield { text: "" };
    return;
  }
  for await (const wav of recordings()) {
    const samples = samplesOf(wav);
    yield { text: samples.length > 0 ? transcribe(filled(samples), language) : "" };
  }
}

/**
 * `--voice-host <engine folder> [model [language | warm-up]]`: recognition in its own process, so
 * a native crash or the GPU driver never reaches the agent. Prints one JSON line per recording and
 * ends with its input.
 */
export async function runVoiceHost(args: string[]): Promise<void> {
  const print = (message: object) =>
    new Promise<void>((done) => {
      process.stdout.write(`${JSON.stringify(message)}\n`, () => done());
    });
  try {
    for await (const answer of answers(args)) await print(answer);
    process.exit(0);
  } catch (error) {
    await print({ error: error instanceof Error ? error.message : String(error) });
    process.exit(1);
  }
}
