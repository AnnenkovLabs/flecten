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
}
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
