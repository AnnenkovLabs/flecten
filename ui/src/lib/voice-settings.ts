import { t } from "./i18n.svelte";
export type VoiceEngine = "api" | "faster-whisper" | "vosk";
export type VoiceLanguage = "auto" | "ru" | "uk" | "en";
export interface LocalVoiceOptions {
  python: string;
  whisperModel: "tiny" | "base" | "small" | "medium" | "large-v3" | "large-v3-turbo";
  voskModel:
    | "vosk-model-small-ru-0.22"
    | "vosk-model-small-en-us-0.15"
    | "vosk-model-small-uk-v3-nano";
  device: "cpu" | "cuda";
}
export interface VoiceSettingsConfig {
  engine?: VoiceEngine;
  provider: string;
  model: string;
  language: VoiceLanguage;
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
  language: VoiceLanguage;
}
export function localVoiceDefaults(): LocalVoiceOptions {
  return {
    python: "python3",
    whisperModel: "small",
    voskModel: "vosk-model-small-ru-0.22",
    device: "cpu",
  };
}
export const WHISPER_MODELS = [
  {
    value: "tiny",
    get label() {
      return t("Tiny · fast, about 75 MB");
    },
  },
  {
    value: "base",
    get label() {
      return t("Base · about 145 MB");
    },
  },
  {
    value: "small",
    get label() {
      return t("Small · balanced, about 465 MB");
    },
  },
  {
    value: "medium",
    get label() {
      return t("Medium · more accurate, about 1.5 GB");
    },
  },
  {
    value: "large-v3-turbo",
    get label() {
      return t("Large v3 turbo · about 1.6 GB");
    },
  },
  {
    value: "large-v3",
    get label() {
      return t("Large v3 · more accurate, about 3 GB");
    },
  },
] as const;
export const VOSK_MODELS = [
  {
    value: "vosk-model-small-ru-0.22",
    get label() {
      return t("Russian · 45 MB");
    },
  },
  {
    value: "vosk-model-small-en-us-0.15",
    get label() {
      return t("English · 40 MB");
    },
  },
  {
    value: "vosk-model-small-uk-v3-nano",
    get label() {
      return t("Українська · 73 MB");
    },
  },
] as const;
