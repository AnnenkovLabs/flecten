import { afterEach, describe, expect, test } from "bun:test";
import { chmod, mkdir, mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";
import { localCommand, resolvePythonCommand } from "../../src/app/voice/local";
import { LocalVoiceOptionsSchema } from "../../src/config/voice";

const cleanups: (() => Promise<unknown>)[] = [];
afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
});

async function appFor(handler: (request: Request) => Response | Promise<Response>) {
  const server = Bun.serve({ port: 0, fetch: handler });
  cleanups.push(async () => server.stop(true));
  const cwd = await mkdtemp(join(tmpdir(), "flecten-voice-"));
  cleanups.push(() => rm(cwd, { recursive: true, force: true }));
  await Bun.write(
    join(cwd, "flecten.config.json"),
    JSON.stringify({
      useDefaults: false,
      provider: "speech",
      model: "test-model",
      providers: {
        speech: {
          protocol: "openai-chat",
          baseUrl: `${server.url}v1`,
          apiKey: "test-voice-secret",
          headers: { "X-Speech-Test": "yes", "Content-Type": "application/json" },
          models: {
            "test-model": { tools: true, context: 128_000, output: 4096, reasoning: false },
          },
        },
      },
      voice: {
        engine: "api",
        provider: "speech",
        model: "whisper-test",
        language: "uk",
      },
      catalog: { autoRefresh: false },
    }),
  );
  const app = await createAppService(cwd);
  cleanups.push(() => app.dispose());
  return { app, handlers: createHandlers(app, () => undefined) };
}

function recording() {
  return {
    type: "voice.transcribe",
    id: crypto.randomUUID(),
    mimeType: "audio/webm;codecs=opus",
    audio: Buffer.from("recorded-audio").toString("base64"),
  };
}

describe("voice through the app and sidecar handlers", () => {
  test("sends multipart audio with saved credentials, model and language, returns plain text", async () => {
    let calls = 0;
    const { handlers, app } = await appFor(async (request) => {
      calls++;
      expect(new URL(request.url).pathname).toBe("/v1/audio/transcriptions");
      expect(request.headers.get("authorization")).toBe("Bearer test-voice-secret");
      expect(request.headers.get("X-Speech-Test")).toBe("yes");
      const form = await request.formData();
      expect(form.get("model")).toBe("whisper-test");
      expect(form.get("language")).toBe("uk");
      expect(form.get("response_format")).toBe("json");
      const file = form.get("file") as File;
      expect(file.name).toBe("voice.webm");
      expect(await file.text()).toBe("recorded-audio");
      return Response.json({ text: "Привіт, світ." });
    });
    expect(await handlers["voice.status"]({ type: "voice.status" })).toEqual({
      voice: {
        engine: "api",
        providerId: "speech",
        provider: "speech",
        model: "whisper-test",
        language: "uk",
      },
      speech: { engine: "off", voice: "F1", ready: false },
    });
    const destination = await app.voice.status();
    const next = app.settings().config;
    await app.saveSettings({
      config: {
        ...next,
        voice: { provider: "speech", model: "changed-after-recording", language: "en" },
      },
    });
    expect(await handlers["voice.transcribe"]({ ...recording(), destination })).toEqual({
      text: "Привіт, світ.",
    });
    expect(calls).toBe(1);
    expect((await app.listSessions()).length).toBe(0);
    expect(JSON.stringify(app.settings())).not.toContain("test-voice-secret");
  });

  test("validates commands before upload and validates the provider response", async () => {
    let calls = 0;
    const { handlers } = await appFor(() => {
      calls++;
      return Response.json({ text: 42 });
    });
    for (const invalid of [{ audio: "%%%" }, { mimeType: "text/plain" }, { id: "../../secret" }]) {
      await expect(handlers["voice.transcribe"]({ ...recording(), ...invalid })).rejects.toThrow();
    }
    expect(calls).toBe(0);
    await expect(handlers["voice.transcribe"](recording())).rejects.toThrow();
    expect(calls).toBe(1);
  });

  test("cancels an in-flight upload and accepts another recording afterward", async () => {
    let arrived!: () => void;
    const started = new Promise<void>((resolve) => {
      arrived = resolve;
    });
    const { handlers } = await appFor(async () => {
      arrived();
      await Bun.sleep(150);
      return Response.json({ text: "late transcript" });
    });
    const input = recording();
    const result = Promise.resolve(handlers["voice.transcribe"](input)).then(
      () => "resolved",
      () => "cancelled",
    );
    await started;
    await handlers["voice.cancel"]({ type: "voice.cancel", id: input.id });
    expect(await result).toBe("cancelled");
    expect(await handlers["voice.transcribe"](recording())).toEqual({ text: "late transcript" });
  });
});

async function localHome() {
  const home = await mkdtemp(join(tmpdir(), "flecten-local-voice-"));
  const previous = process.env.FLECTEN_VOICE_HOME;
  process.env.FLECTEN_VOICE_HOME = home;
  cleanups.push(async () => {
    if (previous === undefined) delete process.env.FLECTEN_VOICE_HOME;
    else process.env.FLECTEN_VOICE_HOME = previous;
    await rm(home, { recursive: true, force: true });
  });
  return home;
}

async function installFixture(home: string, engine: string) {
  const runtime = join(home, "runtimes", engine, "bin/python");
  await mkdir(dirname(runtime), { recursive: true });
  await Bun.write(
    runtime,
    `#!${process.execPath}\nimport ${JSON.stringify(resolve("tests/fixtures/voice-runtime.ts"))};\n`,
  );
  await chmod(runtime, 0o755);
}

test("local engines validate setup, keep audio off the provider and cancel the worker", async () => {
  if (process.platform === "win32") return; // Executable fixture uses a POSIX shebang.
  const home = await localHome();
  let cloudCalls = 0;
  const { app, handlers } = await appFor(() => {
    cloudCalls++;
    return Response.json({ text: "cloud" });
  });
  const config = app.settings().config;
  config.voice = {
    engine: "vosk",
    provider: "speech",
    model: "whisper-1",
    language: "ru",
    local: {
      python: "python3",
      whisperModel: "small",
      voskModel: "vosk-model-small-ru-0.22",
      device: "cpu",
    },
  };
  await app.saveSettings({ config });
  const options = { id: crypto.randomUUID(), engine: "vosk", local: config.voice.local };
  expect(await handlers["voice.check"]({ type: "voice.check", ...options })).toMatchObject({
    voiceSetup: { ready: false },
  });
  await expect(handlers["voice.status"]({ type: "voice.status" })).rejects.toThrow(
    "Engine not installed",
  );
  await expect(
    handlers["voice.prepare"]({ type: "voice.prepare", ...options, engine: "other" }),
  ).rejects.toThrow();

  await installFixture(home, "vosk");
  expect(await handlers["voice.status"]({ type: "voice.status" })).toMatchObject({
    voice: { engine: "vosk", model: "vosk-model-small-ru-0.22" },
  });
  await expect(handlers["voice.transcribe"](recording())).rejects.toThrow("WAV");
  const local = {
    ...recording(),
    mimeType: "audio/wav",
    audio: Buffer.from([1, 2, 3]).toString("base64"),
  };
  expect(await handlers["voice.transcribe"](local)).toEqual({ text: "Локальная диктовка." });
  const captured = JSON.parse(await readFile(join(home, "started.json"), "utf8"));
  expect(captured.audio).toEqual([1, 2, 3]);
  expect(captured.args).toContain("vosk-model-small-ru-0.22");
  expect(captured.request.language).toBe("ru");
  await rm(join(home, "started.json"));
  const input = { ...local, id: crypto.randomUUID(), audio: "AAAA" };
  const result = Promise.resolve(handlers["voice.transcribe"](input)).then(
    () => "resolved",
    () => "cancelled",
  );
  let worker: { pid: number } | undefined;
  for (let attempt = 0; attempt < 300; attempt++) {
    try {
      worker = JSON.parse(await readFile(join(home, "started.json"), "utf8"));
      break;
    } catch {
      await Bun.sleep(5);
    }
  }
  expect(worker).toBeDefined();
  await handlers["voice.cancel"]({ type: "voice.cancel", id: input.id });
  expect(await result).toBe("cancelled");
  if (!worker) throw new Error("Local worker did not start");
  const pid = worker.pid;
  expect(() => process.kill(pid, 0)).toThrow();
  expect(await handlers["voice.transcribe"]({ ...local, id: crypto.randomUUID() })).toEqual({
    text: "Локальная диктовка.",
  });
  expect(cloudCalls).toBe(0);
  expect((await app.listSessions()).length).toBe(0);
});

test("prepares Supertonic by downloading the model only when it is missing", async () => {
  const home = await localHome();
  const module = join(home, "supertonic");
  await mkdir(module);
  await Bun.write(join(module, "__init__.py"), "");
  await Bun.write(
    join(module, "loader.py"),
    `from pathlib import Path

ONNX_MODULES = (
    "onnx/duration_predictor.onnx", "onnx/text_encoder.onnx",
    "onnx/vector_estimator.onnx", "onnx/vocoder.onnx",
)

def has_all_onnx_modules(model_dir):
    return all((model_dir / name).is_file() for name in ONNX_MODULES)

def download_model(model_dir, model_name=None):
    model_dir = Path(model_dir)
    for name in (*ONNX_MODULES, "onnx/tts.json", "onnx/unicode_indexer.json", "voice_styles/F1.json"):
        file = model_dir / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.touch()
    with (Path(__file__).parent / "downloads").open("a") as calls:
        calls.write(model_name)
`,
  );
  const options = LocalVoiceOptionsSchema.parse({});
  const [, ...args] = localCommand("prepare", "supertonic", options);
  const prepare = () => {
    const result = Bun.spawnSync([...resolvePythonCommand(options.python), "-S", ...args], {
      cwd: home,
    });
    expect(result.exitCode).toBe(0);
    return JSON.parse(result.stdout.toString());
  };

  const installed = prepare();
  expect(installed).toMatchObject({ ready: true });
  expect(prepare()).toEqual(installed);
  expect(await readFile(join(module, "downloads"), "utf8")).toBe("supertonic-3");
});

test("reuses warm local processes and replaces only a pending live recording", async () => {
  if (process.platform === "win32") return;
  const home = await localHome();
  await installFixture(home, "faster-whisper");
  await installFixture(home, "supertonic");
  const { app, handlers } = await appFor(() => Response.json({ text: "cloud" }));
  const config = app.settings().config;
  const voice = {
    ...config.voice,
    provider: "speech",
    model: "whisper-test",
    language: "uk" as const,
    local: {
      python: "python3",
      whisperModel: "small" as const,
      voskModel: "vosk-model-small-ru-0.22" as const,
      device: "cpu" as const,
    },
    engine: "faster-whisper" as const,
    speech: {
      engine: "supertonic" as const,
      voice: "F1",
      speed: 1.05,
    },
  };
  await app.saveSettings({ config: { ...config, voice } });
  await handlers["voice.warm"]({ type: "voice.warm" });
  const speak = () =>
    handlers["voice.speak"]({
      type: "voice.speak",
      id: crypto.randomUUID(),
      text: "Hello.",
      language: "en-GB",
    });
  const spoken = await speak();
  expect(spoken).toMatchObject({ speech: { sampleRate: 44_100 } });
  const capture = async (name: string) => JSON.parse(await readFile(join(home, name), "utf8"));
  const firstSpeech = await capture("spoke.json");
  expect(firstSpeech.request.language).toBe("en");
  expect(await speak()).toEqual(spoken);
  expect((await capture("spoke.json")).pid).toBe(firstSpeech.pid);

  const transcribe = (audio: string) =>
    handlers["voice.transcribe"]({
      ...recording(),
      audio,
      mimeType: "audio/wav",
      live: true,
      terms: ["Flecten"],
    });
  const first = Promise.resolve(transcribe("AAAA")).then(
    () => "resolved",
    () => "cancelled",
  );
  const path = join(home, "started.json");
  for (let attempt = 0; attempt < 300 && !(await Bun.file(path).exists()); attempt++)
    await Bun.sleep(5);
  const blocked = await capture("started.json");
  expect(await transcribe("AQID")).toEqual({ text: "Локальная диктовка." });
  expect(await first).toBe("cancelled");
  const next = await capture("started.json");
  expect(next.pid).not.toBe(blocked.pid);
  expect(next.request).toMatchObject({ terms: ["Flecten"], live: true });
  expect(await transcribe("AQID")).toEqual({ text: "Локальная диктовка." });
  expect((await capture("started.json")).pid).toBe(next.pid);
});
