import { MESSAGES } from "./text-messages";

/** Every word the person reads or hears from the harness side, in seven languages. */
export const LANGUAGES = ["en", "ru", "uk", "es", "pt-BR", "ja", "zh-Hans"] as const;
export type Language = (typeof LANGUAGES)[number];

export function languageOf(tag: string): Language {
  const base = tag.toLowerCase().split("-")[0];
  if (base === "pt") return "pt-BR";
  if (base === "zh") return "zh-Hans";
  return LANGUAGES.find((one) => one === base) ?? "en";
}

let current: Language = languageOf(globalThis.navigator?.language ?? "en");
export const language = (): Language => current;
export function setLanguage(next: Language): void {
  current = next;
}

export type MessageKey = keyof typeof MESSAGES;

export function t(key: MessageKey, values: Record<string, string | number> = {}): string {
  const index = LANGUAGES.indexOf(current) - 1;
  let text: string = index < 0 ? key : (MESSAGES[key][index] ?? key);
  for (const [name, value] of Object.entries(values))
    text = text.split(`{${name}}`).join(String(value));
  return text;
}
