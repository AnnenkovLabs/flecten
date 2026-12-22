// Every word of the interface, one file per language in words/. Each is written on its own, not translated word by word.
// A language that misses a key does not compile: all are typed as the shape of ru.
import { type Locale, type System, useStore } from "./core";
import { en } from "./words/en";
import { es } from "./words/es";
import { ja } from "./words/ja";
import { ptBR } from "./words/pt-BR";
import { type Dict, ru } from "./words/ru";
import { uk } from "./words/uk";
import { zhHans } from "./words/zh-Hans";

export const dicts: Record<Locale, Dict> = { en, ru, uk, es, "pt-BR": ptBR, ja, "zh-Hans": zhHans };
export type Words = Dict;
export const useWords = (): Dict => dicts[useStore((s) => s.host.locale)];

/** "$0,64": the decimal sign of the language, no trailing zero. */
export const money = (locale: Locale, v: number) => `$${new Intl.NumberFormat(locale, { maximumFractionDigits: 2 }).format(v)}`;

/** "ControlRight" to "Правый Ctrl", "KeyG" to "G". */
export function keyName(code: string, w: Dict, system: System): string {
  const side = code.endsWith("Left") ? "Left" : code.endsWith("Right") ? "Right" : "";
  const base = side ? code.slice(0, -side.length) : code;
  const name = base === "Meta" || base === "OS" ? w.metaKey[system] : w.talkKeys[base];
  if (name) return side ? w.sideKey(side, name) : name;
  if (code.startsWith("Key")) return code.slice(3);
  if (code.startsWith("Digit")) return code.slice(5);
  if (code.startsWith("Numpad")) return `Num ${code.slice(6)}`;
  return code;
}
