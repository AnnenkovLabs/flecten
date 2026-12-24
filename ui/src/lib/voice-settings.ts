export type VoiceEngine = "api" | "local";
export interface LocalVoiceOptions {
  model?: string;
}
export interface VoiceSettingsConfig {
  engine?: VoiceEngine;
  provider: string;
  model: string;
  /** "auto" or an ISO 639 code. */
  language: string;
  local?: LocalVoiceOptions;
  speech?: SpeechSettingsConfig;
}
export type SpeechEngine = "off" | "supertonic" | "api";
export interface SpeechSettingsConfig {
  engine: SpeechEngine;
  voice: string;
  speed: number;
  provider?: string;
  model?: string | undefined;
}
export function speechDefaults(): SpeechSettingsConfig {
  return { engine: "off", voice: "F1", speed: 1.05 };
}
/** The voice styles that ship with Supertonic: F is female, M is male. */
export const SUPERTONIC_VOICES = ["F1", "F2", "F3", "F4", "F5", "M1", "M2", "M3", "M4", "M5"];
export const SPEECH_SPEED = {
  off: [0.25, 4],
  supertonic: [0.7, 2],
  api: [0.25, 4],
} as const;
export interface VoiceDestination {
  engine?: VoiceEngine;
  providerId: string;
  model: string;
  language: string;
  /** The model is fast enough to show the words while the user talks. */
  live?: boolean;
}
export interface VoiceModel {
  id: string;
  name: string;
  bytes: number;
  languages: string[];
  /** Effective languages this model does not know. */
  missing: string[];
  /** Mean error percent over the effective languages it knows. */
  error?: number;
  installed: boolean;
  speed: "fast" | "slow" | "no-memory";
}
export interface VoiceSetup {
  engine: boolean;
  languages: string[];
  device?: string;
  recommended?: string;
  models: VoiceModel[];
  /** Present while a prepare downloads; without a model it is the engine. */
  download?: { model?: string; received: number; total: number };
}
