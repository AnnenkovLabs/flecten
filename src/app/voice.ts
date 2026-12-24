import { z } from "zod";
import type { HarnessConfig } from "../config/schema";
import { LanguageTagSchema } from "../config/translation";
import { defaultSpeech, VoiceLanguageSchema } from "../config/voice";
import { messageOf } from "../core/session/failure";
import { chatGptPool } from "../providers/chatgpt/pool";
import { Mutex } from "../util/mutex";
import { voiceApi } from "./voice/api";
import { engineInstalled, modelInstalled } from "./voice/install";
import { localSpeech } from "./voice/local";
import { knows, modelLanguage, type VoiceModel, voiceModel } from "./voice/models";
import { localSetup } from "./voice/setup";
import { SpeechProcess } from "./voice/speech-process";
import { checkSpeech, prepareSpeech } from "./voice/synthesis";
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
  /** Another recording follows soon, so a local model stays loaded for it. */
  live: z.boolean().default(false),
  destination: z
    .object({
      providerId: z.string().min(1).max(200),
      engine: z.enum(["api", "local"]).default("api"),
      model: z.string().trim().min(1).max(200),
      language: VoiceLanguageSchema,
    })
    .optional(),
});
const SpeechInput = z.object({
  id: AudioInput.shape.id,
  text: z.string().min(1).max(1000),
  language: LanguageTagSchema,
});
const SpeechSetupInput = z.object({ id: AudioInput.shape.id });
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
export function voiceService(config: () => HarnessConfig, command?: readonly string[]) {
  const pending = new Map<string, AbortController>();
  const synthesis = new Map<string, AbortController>();
  const synthesizer = new SpeechProcess();
  const apiSpeech = new Mutex();
  const lifetime = new AbortController();
  const speech = localSpeech(command);
  const setup = localSetup(speech, lifetime.signal);

  function installedModel(id: string | undefined): VoiceModel {
    const model = voiceModel(id);
    if (!model) throw new Error("Choose a speech model in Settings -> General -> Voice input.");
    if (!engineInstalled() || !modelInstalled(model)) {
      throw new Error(
        "The speech model is not downloaded. Open Settings -> General -> Voice input.",
      );
    }
    return model;
  }

  /** What a local model is told to expect; "auto" lets it hear the language itself. */
  async function spokenLanguage(model: VoiceModel, language: string, signal: AbortSignal) {
    const spoken = language === "auto" ? await setup.languages(signal) : [language];
    const [only, ...others] = spoken.map(modelLanguage);
    return only && others.length === 0 && knows(model, only) ? only : "auto";
  }

  const signalFor = (ms: number, controller = lifetime) =>
    AbortSignal.any([controller.signal, lifetime.signal, AbortSignal.timeout(ms)]);

  /** Speech has its own requests: an answer may be spoken while the next words are recognized. */
  async function speaking<T>(id: string, task: (controller: AbortController) => Promise<T>) {
    if (synthesis.has(id)) throw new Error("Voice request already in progress.");
    const controller = new AbortController();
    synthesis.set(id, controller);
    try {
      return await task(controller);
    } finally {
      synthesis.delete(id);
    }
  }

  return {
    async status() {
      const currentConfig = config();
      const engine = currentConfig.voice?.engine ?? "api";
      if (engine === "local") {
        const model = installedModel(currentConfig.voice?.local.model);
        const language = currentConfig.voice?.language ?? "auto";
        const spoken = await spokenLanguage(model, language, lifetime.signal);
        // Asking for the graphics card starts a process too. Two at once compete for the cache of
        // the driver, and the loser compiles for half a minute what the warm-up had prepared.
        const live = await setup.live(model, lifetime.signal);
        lifetime.signal.throwIfAborted();
        speech.preload(model, spoken);
        return {
          engine,
          providerId: engine,
          provider: model.name,
          model: model.id,
          language,
          live,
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
        if (engine === "supertonic")
          return { engine, voice, ...(await checkSpeech(voice, signalFor(15_000))) };
        voiceApi(current, provider || current.provider, "speech");
        return { engine, voice, ready: true };
      } catch (error) {
        return { engine, voice, ready: false, message: messageOf(error) };
      }
    },
    async transcribe(input: unknown): Promise<string> {
      const { id: recordingId, audio, mimeType, live, destination } = AudioInput.parse(input);
      if (pending.size > 0) throw new Error("Transcription already in progress.");
      const currentConfig = config();
      const engine = destination?.engine ?? currentConfig.voice?.engine ?? "api";
      const controller = new AbortController();
      pending.set(recordingId, controller);
      try {
        const bytes = Buffer.from(audio, "base64");
        if (
          bytes.length > (engine === "api" ? 2 * 1024 * 1024 : 2_900_044) ||
          bytes.toString("base64") !== audio
        ) {
          throw new Error("Recording exceeds 90 seconds or is corrupted.");
        }
        if (engine !== "api") {
          if (mimeType !== "audio/wav")
            throw new Error("Local speech recognition requires 16 kHz mono PCM16 WAV.");
          const model = installedModel(destination?.model ?? currentConfig.voice?.local.model);
          const language = destination?.language ?? currentConfig.voice?.language ?? "auto";
          const signal = signalFor(300_000, controller);
          const spoken = await spokenLanguage(model, language, signal);
          return await speech.transcribe(model, spoken, bytes, signal, live);
        }
        const provider = voiceApi(
          currentConfig,
          destination?.providerId ?? (currentConfig.voice?.provider || currentConfig.provider),
          "transcriptions",
        );
        if (provider.signIn) {
          return await transcribeChatGpt(bytes, mimeType, signalFor(60_000, controller));
        }
        const model = destination?.model ?? currentConfig.voice?.model ?? "whisper-1";
        const language = destination?.language ?? currentConfig.voice?.language ?? "auto";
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
        pending.delete(recordingId);
      }
    },
    async speak(input: unknown) {
      const { id, text, language } = SpeechInput.parse(input);
      const current = config();
      const { engine, provider, model, voice, speed } = current.voice?.speech ?? defaultSpeech;
      if (engine === "off") throw new Error("Speech synthesis is off.");
      return speaking(id, async (controller) => {
        if (engine === "supertonic") {
          const audio = await synthesizer.request(
            {
              type: "speak",
              text,
              language: language.split("-")[0]?.toLowerCase() ?? "na",
              voice,
              speed,
              maxBytes: MAX_WAV_BYTES,
            },
            signalFor(120_000, controller),
          );
          if (!Buffer.isBuffer(audio)) throw new Error("The speech engine returned no audio.");
          return speechWav(audio);
        }
        const api = voiceApi(current, provider || current.provider, "speech");
        const body = JSON.stringify({
          model: model ?? "tts-1",
          voice,
          input: text,
          response_format: "wav",
          speed,
        });
        const signal = signalFor(60_000, controller);
        return apiSpeech.run(async () => {
          const response = await api.post(body, signal);
          return speechWav(Buffer.from(await response.arrayBuffer()));
        }, signal);
      });
    },
    /** Loads the local models before the first words, for a conversation that is about to start. */
    warm() {
      const current = config().voice;
      if (current?.engine === "local") void this.status().catch(() => undefined);
      if (current?.speech?.engine === "supertonic")
        void synthesizer.request({ type: "warm" }, signalFor(120_000)).catch(() => undefined);
    },
    setup: setup.run,
    async prepareSpeech(input: unknown) {
      const { id } = SpeechSetupInput.parse(input);
      const { python, voice } = config().voice?.speech ?? defaultSpeech;
      return speaking(id, (controller) =>
        prepareSpeech(python, voice, signalFor(900_000, controller)),
      );
    },
    cancel(id: string) {
      pending.get(id)?.abort();
      synthesis.get(id)?.abort();
      setup.cancel(id);
    },
    dispose() {
      lifetime.abort();
      speech.dispose();
      synthesizer.reset();
    },
  };
}
