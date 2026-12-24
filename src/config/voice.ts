import { z } from "zod";

export const VoiceLanguageSchema = z.string().regex(/^(auto|[a-z]{2,3})$/);
export const SpeechConfigSchema = z.object({
  engine: z.enum(["supertonic", "api", "off"]).default("off"),
  provider: z.string().max(200).optional(),
  model: z.string().trim().min(1).max(200).optional(),
  voice: z.string().trim().min(1).max(200).default("F1"),
  speed: z.number().positive().default(1.05),
  /** Creates the environment of the local engine; not shown in Settings. */
  python: z.string().trim().min(1).max(4096).default("python3"),
});
export const defaultSpeech = SpeechConfigSchema.parse({});
export const VoiceConfigSchema = z.object({
  // Settings saved before the switch to one local engine name the removed engines.
  engine: z.preprocess(
    (value) => (value === "faster-whisper" || value === "vosk" ? "local" : value),
    z.enum(["api", "local"]).optional(),
  ),
  provider: z.string().max(200).default(""),
  model: z.string().trim().min(1).max(200).default("whisper-1"),
  language: VoiceLanguageSchema.default("auto"),
  speech: SpeechConfigSchema.optional(),
  local: z.object({ model: z.string().max(100).optional() }).default({}),
});
export const LocalVoiceRequestSchema = z.object({
  id: z.string().uuid(),
  language: VoiceLanguageSchema,
  model: z.string().max(100).optional(),
});
