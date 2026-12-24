import { z } from "zod";
import catalog from "./models.json";

const VoiceModelSchema = z.object({
  id: z.string().min(1),
  name: z.string().min(1),
  repo: z.string().min(1),
  revision: z.string().min(1),
  file: z.string().min(1),
  sha256: z.string().length(64),
  bytes: z.number().int().positive(),
  cpuSpeed: z.number().positive(),
  integratedSpeed: z.number().positive(),
  /** Error percent on private English conversations of the Open ASR Leaderboard. */
  conversation: z.number().positive(),
  /** Error percent on read speech by language the model knows; null where it was not measured. */
  errors: z.record(z.string(), z.number().nullable()),
});
export type VoiceModel = z.infer<typeof VoiceModelSchema>;

export interface Computer {
  memory: number;
  gpu?: { name: string; memory: number; integrated: boolean };
}

export const VOICE_MODELS: readonly VoiceModel[] = z.array(VoiceModelSchema).parse(catalog);

export function voiceModel(id: string | undefined): VoiceModel | undefined {
  return VOICE_MODELS.find((model) => model.id === id);
}

const MODEL_CODES: Readonly<Record<string, string>> = { fil: "tl", nb: "no", jv: "jw" };

export function modelLanguage(code: string): string {
  return MODEL_CODES[code] ?? code;
}

export function knows(model: VoiceModel, code: string): boolean {
  return Object.hasOwn(model.errors, modelLanguage(code));
}

/** The model with its working memory, as measured with every model of the catalog. */
const needs = (model: VoiceModel) => model.bytes * 1.5;

export function speedOn(model: VoiceModel, computer: Computer): "fast" | "slow" | "no-memory" {
  const { gpu } = computer;
  // The system and other programs keep half of the main memory.
  const memory = computer.memory / 2;
  if (gpu && needs(model) <= (gpu.integrated ? memory : gpu.memory)) {
    return gpu.integrated && model.integratedSpeed < 3 ? "slow" : "fast";
  }
  // Without a card that holds the model it runs on the processor.
  if (needs(model) > memory) return "no-memory";
  return model.cpuSpeed < 3 ? "slow" : "fast";
}

export function meanError(model: VoiceModel, languages: readonly string[]): number | undefined {
  const errors = languages
    .map((code) => model.errors[modelLanguage(code)])
    .filter((error) => typeof error === "number");
  if (errors.length === 0) return undefined;
  return errors.reduce((sum, error) => sum + error, 0) / errors.length;
}

export function recommend(computer: Computer, languages: readonly string[]): string | undefined {
  const fits = VOICE_MODELS.filter((model) => speedOn(model, computer) !== "no-memory");
  const known = (model: VoiceModel) => languages.filter((code) => knows(model, code)).length;
  const most = Math.max(...fits.map(known));
  let best = fits.filter((model) => known(model) === most);
  const fast = best.filter((model) => speedOn(model, computer) === "fast");
  if (fast.length > 0) best = fast;
  // Read speech alone favours models that stumble on live talk, which dictation is.
  // ponytail: live talk is measured in English only; use the user's language once it is published.
  const score = (model: VoiceModel) => (meanError(model, languages) ?? 100) + model.conversation;
  const lowest = Math.min(...best.map(score));
  return best
    .filter((model) => score(model) <= lowest + 0.3)
    .sort((a, b) => b.cpuSpeed - a.cpuSpeed)[0]?.id;
}
