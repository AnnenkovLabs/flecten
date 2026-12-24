import { LocalVoiceRequestSchema } from "../../config/voice";
import { engineInstalled, installEngine, installModel, modelInstalled } from "./install";
import { computerLanguages } from "./languages";
import type { LocalSpeech } from "./local";
import {
  knows,
  meanError,
  recommend,
  speedOn,
  VOICE_MODELS,
  type VoiceModel,
  voiceModel,
} from "./models";

export interface VoiceSetup {
  engine: boolean;
  languages: string[];
  device?: string;
  recommended?: string;
  models: {
    id: string;
    name: string;
    bytes: number;
    languages: string[];
    missing: string[];
    error?: number;
    installed: boolean;
    speed: "fast" | "slow" | "no-memory";
  }[];
  download?: { model?: string; received: number; total: number };
}

/** `voice.check` and `voice.prepare`, in a slot of their own: a download never blocks dictation. */
export function localSetup(speech: LocalSpeech, lifetime: AbortSignal) {
  let preparing: { id: string; controller: AbortController } | undefined;
  let download: VoiceSetup["download"];
  let computer: Awaited<ReturnType<LocalSpeech["devices"]>> | undefined;
  let heard: string[] | undefined;

  /** The computer's languages as last read. */
  async function languages(signal: AbortSignal): Promise<string[]> {
    heard ??= await computerLanguages(signal);
    return heard;
  }

  async function describe(language: string, signal: AbortSignal): Promise<VoiceSetup> {
    // Checks during a download follow its progress and keep the languages already read.
    if (!preparing) heard = undefined;
    const spoken = language === "auto" ? await languages(signal) : [language];
    const engine = engineInstalled();
    if (engine) computer ??= await speech.devices(signal);
    const known = engine ? computer : undefined;
    const recommended = known && recommend(known, spoken);
    return {
      engine,
      languages: spoken,
      ...(known ? { device: known.device } : {}),
      ...(recommended ? { recommended } : {}),
      models: VOICE_MODELS.map((model) => {
        const error = meanError(model, spoken);
        return {
          id: model.id,
          name: model.name,
          bytes: model.bytes,
          languages: Object.keys(model.errors),
          missing: spoken.filter((code) => !knows(model, code)),
          ...(error === undefined ? {} : { error: Math.round(error * 10) / 10 }),
          installed: modelInstalled(model),
          speed: known ? speedOn(model, known) : "fast",
        };
      }),
      ...(download ? { download } : {}),
    };
  }

  return {
    languages,
    /** Whether the model keeps up with speech, so its words can appear while the user talks. */
    async live(model: VoiceModel, signal: AbortSignal): Promise<boolean> {
      computer ??= await speech.devices(signal);
      return speedOn(model, computer) === "fast";
    },
    async run(input: unknown, prepare: boolean): Promise<VoiceSetup> {
      const { id, language, model: modelId } = LocalVoiceRequestSchema.parse(input);
      if (!prepare) {
        return describe(language, AbortSignal.any([lifetime, AbortSignal.timeout(15_000)]));
      }
      if (preparing) throw new Error("A speech model is already being downloaded.");
      const model = voiceModel(modelId);
      if (modelId && !model) throw new Error("Unknown speech model.");
      const controller = new AbortController();
      preparing = { id, controller };
      try {
        const signal = AbortSignal.any([controller.signal, lifetime]);
        await installEngine(signal, (received, total) => {
          download = { received, total };
        });
        if (model) {
          await installModel(model, signal, (received) => {
            download = { model: model.id, received, total: model.bytes };
          });
        }
        if (model) {
          download = { model: model.id, received: model.bytes, total: model.bytes };
          await speech.warmUp(model, signal);
        }
        download = undefined;
        return await describe(language, signal);
      } finally {
        preparing = undefined;
        download = undefined;
      }
    },
    cancel(id: string): void {
      if (preparing?.id === id) preparing.controller.abort();
    },
  };
}
