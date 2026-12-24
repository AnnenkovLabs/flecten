import { z } from "zod";
import type { HarnessConfig } from "../config/schema";
import { VoiceLanguageSchema } from "../config/voice";
import { chatGptPool } from "../providers/chatgpt/pool";
import { resolveApiKey } from "../providers/registry";
import { createProviderFetch } from "../providers/transport";
import { engineInstalled, modelInstalled } from "./voice/install";
import { localSpeech } from "./voice/local";
import { knows, modelLanguage, type VoiceModel, voiceModel } from "./voice/models";
import { localSetup } from "./voice/setup";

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
  /** The words so far, while the user is still talking; only a local model answers these. */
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

  function target(providerId?: string) {
    const current = config();
    const id = providerId ?? (current.voice?.provider || current.provider);
    const provider = current.providers[id];
    if (!provider || !["openai-chat", "openai-responses"].includes(provider.protocol)) {
      throw new Error(
        "Select a speech recognition provider in Settings -> General -> Voice input.",
      );
    }
    return { current, id, provider };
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
      const { current, id, provider } = target();
      return {
        engine: "api" as const,
        providerId: id,
        provider: provider.name ?? id,
        // ChatGPT dictation has no model to choose.
        model: provider.signIn ? "ChatGPT" : (current.voice?.model ?? "whisper-1"),
        language: current.voice?.language ?? "auto",
      };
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
          const signal = AbortSignal.any([
            controller.signal,
            lifetime.signal,
            AbortSignal.timeout(300_000),
          ]);
          const spoken = await spokenLanguage(model, language, signal);
          return await speech.transcribe(model, spoken, bytes, signal, live);
        }
        if (live) throw new Error("Live text needs a speech model on this computer.");
        const { current, id, provider } = target(destination?.providerId);
        if (provider.signIn) {
          return await transcribeChatGpt(bytes, mimeType, controller.signal);
        }
        const model = destination?.model ?? current.voice?.model ?? "whisper-1";
        const language = destination?.language ?? current.voice?.language ?? "auto";
        const key = resolveApiKey(id, provider);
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
        const headers = new Headers(provider.headers);
        headers.delete("Content-Type");
        if (key) headers.set("Authorization", `Bearer ${key}`);
        const transport = createProviderFetch({
          headers: Object.fromEntries(headers),
          ...(provider.proxy ? { proxy: provider.proxy } : {}),
          timeoutMs: 60_000,
        });
        const url = new URL(provider.baseUrl);
        if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) {
          throw new Error("Use an HTTP or HTTPS URL without embedded credentials.");
        }
        if (!url.pathname.endsWith("/")) url.pathname += "/";
        url.pathname += "audio/transcriptions";
        const response = await transport(url, {
          method: "POST",
          body,
          redirect: "error",
          signal: AbortSignal.any([controller.signal, AbortSignal.timeout(60_000)]),
        });
        return Transcript.parse(await response.json()).text;
      } finally {
        pending.delete(recordingId);
      }
    },
    setup: setup.run,
    cancel(id: string) {
      pending.get(id)?.abort();
      setup.cancel(id);
    },
    dispose() {
      lifetime.abort();
      for (const controller of pending.values()) controller.abort();
      speech.dispose();
    },
  };
}
