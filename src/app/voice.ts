import { z } from "zod";
import type { HarnessConfig } from "../config/schema";
import { LanguageTagSchema } from "../config/translation";
import { defaultSpeech, LocalVoiceOptionsSchema, LocalVoiceRequestSchema } from "../config/voice";
import { messageOf } from "../core/session/failure";
import { chatGptPool } from "../providers/chatgpt/pool";
import { Mutex } from "../util/mutex";
import { voiceApi } from "./voice/api";
import { checkLocalVoice, localModel, prepareLocalVoice, SUPER_TONIC_MODEL } from "./voice/local";
import { LocalVoiceProcesses } from "./voice/process";
import { MAX_WAV_BYTES, speechWav } from "./voice/wav";

const AudioInput = z.object({
  id: z.string().uuid(),
  audio: z
    .string()
    .min(4)
    .max(3_900_000)
    .regex(/^[A-Za-z0-9+/]+={0,2}$/),
  mimeType: z.enum([
    "audio/webm",
    "audio/webm;codecs=opus",
    "audio/ogg;codecs=opus",
    "audio/mp4",
    "audio/wav",
  ]),
  terms: z.array(z.string().max(80)).max(100).optional(),
  live: z.boolean().optional(),
  destination: z
    .object({
      providerId: z.string().min(1).max(200),
      engine: z.enum(["api", "faster-whisper", "vosk"]).default("api"),
      model: z.string().trim().min(1).max(200),
      language: z.enum(["auto", "ru", "uk", "en"]),
    })
    .optional(),
});
const SpeechInput = z.object({
  id: AudioInput.shape.id,
  text: z.string().min(1).max(1000),
  language: LanguageTagSchema,
});
const Transcript = z.object({ text: z.string().max(200_000) });

/** The extensions ChatGPT reads, by container type. */
const CHATGPT_FILES = {
  "audio/webm": "audio.webm",
  "audio/ogg": "audio.ogg",
  "audio/mp4": "audio.m4a",
  "audio/wav": "audio.wav",
} as const;

/** The dictation endpoint of the ChatGPT app: the recording alone, no model or language. */
async function transcribeChatGpt(bytes: Buffer, mimeType: string, signal: AbortSignal) {
  const type = mimeType.split(";")[0] as keyof typeof CHATGPT_FILES;
  const body = new FormData();
  body.set("file", new Blob([new Uint8Array(bytes)], { type }), CHATGPT_FILES[type]);
  const response = await chatGptPool.request(
    "transcribe",
    { method: "POST", body },
    AbortSignal.any([signal, AbortSignal.timeout(60_000)]),
  );
  if (!response.ok) throw new Error(`ChatGPT could not transcribe (${response.status}).`);
  return Transcript.parse(await response.json()).text;
}

/** Audio is transient: never written to the conversation, filesystem or model context. */
export function voiceService(config: () => HarnessConfig) {
  const pending = new Map<string, AbortController>();
  const lifetime = new AbortController();
  const processes = new LocalVoiceProcesses();
  const apiSpeech = new Mutex();
  let transcription: { controller: AbortController; live: boolean } | undefined;
  let settingUp = false;
  let configuredVoice = JSON.stringify(config().voice);

  function signalFor(ms: number, controller = lifetime) {
    return AbortSignal.any([controller.signal, lifetime.signal, AbortSignal.timeout(ms)]);
  }

  function track(id: string): AbortController {
    if (pending.has(id)) throw new Error("Voice request already in progress.");
    const controller = new AbortController();
    pending.set(id, controller);
    return controller;
  }

  return {
    async status() {
      const currentConfig = config();
      const engine = currentConfig.voice?.engine ?? "api";
      if (engine !== "api") {
        const options = LocalVoiceOptionsSchema.parse(currentConfig.voice?.local ?? {});
        const ready = await checkLocalVoice(engine, options, signalFor(15_000));
        if (!ready.ready) throw new Error(ready.message);
        return {
          engine,
          providerId: engine,
          provider: engine === "vosk" ? "Vosk · local" : "faster-whisper · local",
          model: localModel(engine, options),
          language: currentConfig.voice?.language ?? "auto",
        };
      }
      const id = currentConfig.voice?.provider || currentConfig.provider;
      const provider = voiceApi(currentConfig, id, "transcriptions");
      return {
        engine: "api" as const,
        providerId: id,
        provider: provider.label,
        // ChatGPT dictation has no model to choose.
        model: provider.signIn ? "ChatGPT" : (currentConfig.voice?.model ?? "whisper-1"),
        language: currentConfig.voice?.language ?? "auto",
      };
    },
    async speechStatus() {
      const current = config();
      const { engine, voice, provider } = current.voice?.speech ?? defaultSpeech;
      if (engine === "off") return { engine, voice, ready: false };
      try {
        if (engine === "supertonic") {
          const options = LocalVoiceOptionsSchema.parse(current.voice?.local ?? {});
          const status = await checkLocalVoice(engine, options, signalFor(15_000), voice);
          return { engine, voice, ...status };
        }
        voiceApi(current, provider || current.provider, "speech");
        return { engine, voice, ready: true };
      } catch (error) {
        return { engine, voice, ready: false, message: messageOf(error) };
      }
    },
    async transcribe(input: unknown): Promise<string> {
      const { id, audio, mimeType, destination, terms, live } = AudioInput.parse(input);
      if (settingUp || (transcription && !(live && transcription.live)))
        throw new Error("Transcription already in progress.");
      const currentConfig = config();
      const engine = destination?.engine ?? currentConfig.voice?.engine ?? "api";
      const bytes = Buffer.from(audio, "base64");
      if (
        bytes.length > (engine === "api" ? 2 * 1024 * 1024 : 2_900_044) ||
        bytes.toString("base64") !== audio
      )
        throw new Error("Recording exceeds 90 seconds or is corrupted.");
      if (engine !== "api" && mimeType !== "audio/wav")
        throw new Error("Local speech recognition requires 16 kHz mono PCM16 WAV.");
      const controller = track(id);
      transcription?.controller.abort();
      transcription = { controller, live: live ?? false };
      try {
        const language = destination?.language ?? currentConfig.voice?.language ?? "auto";
        if (engine !== "api") {
          const options = LocalVoiceOptionsSchema.parse(currentConfig.voice?.local ?? {});
          const reply = await processes.request(
            engine,
            destination?.model ?? localModel(engine, options),
            options,
            {
              type: "transcribe",
              language,
              ...(terms ? { terms } : {}),
              ...(live ? { live } : {}),
            },
            signalFor(300_000, controller),
            bytes,
          );
          return Transcript.parse(reply).text;
        }
        const providerId =
          destination?.providerId ?? (currentConfig.voice?.provider || currentConfig.provider);
        const provider = voiceApi(currentConfig, providerId, "transcriptions");
        if (provider.signIn)
          return await transcribeChatGpt(bytes, mimeType, signalFor(60_000, controller));
        const model = destination?.model ?? currentConfig.voice?.model ?? "whisper-1";
        const body = new FormData();
        const extension =
          mimeType === "audio/wav"
            ? "wav"
            : mimeType === "audio/mp4"
              ? "mp4"
              : mimeType.startsWith("audio/ogg")
                ? "ogg"
                : "webm";
        body.set("file", new Blob([bytes], { type: mimeType }), `voice.${extension}`);
        body.set("model", model);
        body.set("response_format", "json");
        if (language !== "auto") {
          body.set("language", language);
        }
        const response = await provider.post(body, signalFor(60_000, controller));
        return Transcript.parse(await response.json()).text;
      } finally {
        pending.delete(id);
        if (transcription?.controller === controller) transcription = undefined;
      }
    },
    async speak(input: unknown) {
      const { id, text, language } = SpeechInput.parse(input);
      const current = config();
      const speech = current.voice?.speech ?? defaultSpeech;
      if (speech.engine === "off") throw new Error("Speech synthesis is off.");
      const controller = track(id);
      try {
        if (speech.engine === "supertonic") {
          const options = LocalVoiceOptionsSchema.parse(current.voice?.local ?? {});
          const audio = await processes.request(
            "supertonic",
            SUPER_TONIC_MODEL,
            options,
            {
              type: "speak",
              text,
              language: language.split("-")[0]?.toLowerCase() ?? "na",
              voice: speech.voice,
              speed: speech.speed,
              maxBytes: MAX_WAV_BYTES,
            },
            signalFor(120_000, controller),
          );
          if (!Buffer.isBuffer(audio)) throw new Error("Local speech engine did not return audio.");
          return speechWav(audio);
        }
        const provider = voiceApi(current, speech.provider || current.provider, "speech");
        const body = JSON.stringify({
          model: speech.model ?? "tts-1",
          voice: speech.voice,
          input: text,
          response_format: "wav",
          speed: speech.speed,
        });
        const signal = signalFor(60_000, controller);
        return await apiSpeech.run(async () => {
          const response = await provider.post(body, signal);
          return speechWav(Buffer.from(await response.arrayBuffer()));
        }, signal);
      } finally {
        pending.delete(id);
      }
    },
    warm() {
      const current = config().voice;
      const options = LocalVoiceOptionsSchema.parse(current?.local ?? {});
      const signal = signalFor(120_000);
      if (current?.engine === "faster-whisper" || current?.engine === "vosk")
        void processes
          .request(
            current.engine,
            localModel(current.engine, options),
            options,
            { type: "warm" },
            signal,
          )
          .catch(() => undefined);
      if (current?.speech?.engine === "supertonic")
        void processes
          .request("supertonic", SUPER_TONIC_MODEL, options, { type: "warm" }, signal)
          .catch(() => undefined);
    },
    async setup(input: unknown, prepare: boolean) {
      const { id, ...options } = LocalVoiceRequestSchema.extend({ id: AudioInput.shape.id }).parse(
        input,
      );
      if (settingUp || transcription)
        throw new Error("Voice setup or transcription is already running.");
      const controller = track(id);
      settingUp = true;
      try {
        return await (prepare ? prepareLocalVoice : checkLocalVoice)(
          options.engine,
          options.local,
          signalFor(prepare ? 900_000 : 15_000, controller),
          config().voice?.speech?.voice,
        );
      } finally {
        settingUp = false;
        pending.delete(id);
      }
    },
    cancel(id: string) {
      pending.get(id)?.abort();
    },
    configure() {
      const currentVoice = JSON.stringify(config().voice);
      if (currentVoice !== configuredVoice) processes.reset();
      configuredVoice = currentVoice;
    },
    dispose() {
      lifetime.abort();
      processes.reset();
    },
  };
}
