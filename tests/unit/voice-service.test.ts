import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, truncate } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";
import { voiceService } from "../../src/app/voice";
import { engineDir, libraryName, modelPath } from "../../src/app/voice/install";
import { voiceModel } from "../../src/app/voice/models";
import { VoiceConfigSchema } from "../../src/config/voice";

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
          models: { "test-model": { tools: true } },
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

test("the local engine names what is missing, keeps audio off the provider and cancels", async () => {
  const home = await mkdtemp(join(tmpdir(), "flecten-local-voice-"));
  const previous = process.env.FLECTEN_VOICE_HOME;
  process.env.FLECTEN_VOICE_HOME = home;
  cleanups.push(async () => {
    if (previous === undefined) delete process.env.FLECTEN_VOICE_HOME;
    else process.env.FLECTEN_VOICE_HOME = previous;
    await rm(home, { recursive: true, force: true });
  });
  let cloudCalls = 0;
  const { app } = await appFor(() => {
    cloudCalls++;
    return Response.json({ text: "cloud" });
  });
  const voice = voiceService(
    () => app.settings().config,
    [process.execPath, resolve("tests/fixtures/voice-runtime.ts")],
  );
  cleanups.push(async () => voice.dispose());
  const choose = async (local: { model?: string }) => {
    const config = app.settings().config;
    config.voice = { ...VoiceConfigSchema.parse({ engine: "local", language: "ru" }), local };
    await app.saveSettings({ config });
  };
  const wav = (bytes: number[]) => ({
    ...recording(),
    mimeType: "audio/wav",
    audio: Buffer.from(bytes).toString("base64"),
  });

  await choose({});
  await expect(voice.status()).rejects.toThrow("Choose a speech model");
  await choose({ model: "parakeet-ultra" });
  await expect(voice.status()).rejects.toThrow("not downloaded");
  await expect(voice.transcribe(wav([1]))).rejects.toThrow("not downloaded");
  const check = { id: crypto.randomUUID(), language: "ru" };
  expect(await voice.setup(check, false)).toMatchObject({ engine: false, languages: ["ru"] });

  const model = voiceModel("parakeet-ultra");
  if (!model) throw new Error("The catalog has no parakeet-ultra");
  await mkdir(engineDir(), { recursive: true });
  await Bun.write(join(engineDir(), libraryName()), "fixture");
  await mkdir(dirname(modelPath(model)), { recursive: true });
  // A sparse file of the pinned size takes no disk space.
  await Bun.write(modelPath(model), "");
  await truncate(modelPath(model), model.bytes);

  const ready = await voice.setup(check, false);
  expect(ready).toMatchObject({ engine: true, device: "Fixture GPU" });
  expect(ready.recommended).toBeDefined();
  expect(ready.models.find(({ id }) => id === model.id)).toMatchObject({
    installed: true,
    missing: [],
    speed: "fast",
  });
  await expect(voice.setup({ ...check, model: "other" }, true)).rejects.toThrow("Unknown");

  const destination = await voice.status();
  expect(destination).toEqual({
    engine: "local",
    providerId: "local",
    provider: model.name,
    model: model.id,
    language: "ru",
    live: true,
  });
  await expect(voice.transcribe(recording())).rejects.toThrow("WAV");
  expect(await voice.transcribe({ ...wav([1, 2, 3]), destination })).toBe("Локальная диктовка.");
  const captured = JSON.parse(await readFile(join(home, "started.json"), "utf8"));
  expect(captured.audio).toEqual([1, 2, 3]);
  expect(captured.args.slice(1)).toEqual([modelPath(model), "ru"]);

  // The words while talking and the final ones come from one loaded model.
  const started = async () => JSON.parse(await readFile(join(home, "started.json"), "utf8"));
  await voice.transcribe({ ...wav([4]), live: true });
  const { pid: talking } = await started();
  await voice.transcribe(wav([4, 5]));
  expect(await started()).toMatchObject({ pid: talking, audio: [4, 5], answers: 2 });
  expect(() => process.kill(talking, 0)).toThrow();
  expect(await voice.transcribe(wav([9]))).toBe("Локальная диктовка.");
  expect(await started()).toMatchObject({ audio: [9], backends: "cpu" });

  await rm(join(home, "started.json"));
  const input = wav([0, 0, 0]);
  const result = voice.transcribe(input).then(
    () => "resolved",
    () => "cancelled",
  );
  let worker: { pid: number } | undefined;
  for (let attempt = 0; attempt < 600 && !worker; attempt++) {
    try {
      worker = JSON.parse(await readFile(join(home, "started.json"), "utf8"));
    } catch {
      await Bun.sleep(5);
    }
  }
  if (!worker) throw new Error("Local worker did not start");
  voice.cancel(input.id);
  expect(await result).toBe("cancelled");
  const { pid } = worker;
  expect(() => process.kill(pid, 0)).toThrow();
  expect(await voice.transcribe(wav([1]))).toBe("Локальная диктовка.");
  expect(cloudCalls).toBe(0);
  expect((await app.listSessions()).length).toBe(0);
});
