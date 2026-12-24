import { randomInt } from "node:crypto";
import { WORDS } from "./words";

export interface PasswordOptions {
  /** Characters, or with `words` the number of words from 3 to 12. */
  length: number;
  digits: boolean;
  symbols: boolean;
  words: boolean;
}

const LETTERS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS = "0123456789";
const SYMBOLS = "!@#$%^&*-_=+?";

const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));
/** `randomInt` has no modulo bias. */
const pick = (from: ArrayLike<string>) => from[randomInt(from.length)] ?? "";

function passphrase({ length, digits, symbols }: PasswordOptions): string {
  const words = Array.from({ length: clamp(length, 3, 12) }, () => pick(WORDS));
  if (digits) words[randomInt(words.length)] += String(randomInt(10, 100));
  return words.join(symbols ? pick(SYMBOLS) : "-");
}

export function generatePassword(options: PasswordOptions): string {
  if (options.words) return passphrase(options);
  const sets = [
    LETTERS,
    ...(options.digits ? [DIGITS] : []),
    ...(options.symbols ? [SYMBOLS] : []),
  ];
  const alphabet = sets.join("");
  const length = clamp(options.length, 8, 128);
  // Drawn again until every chosen kind is in it, so all accepted passwords stay equally likely.
  for (;;) {
    const password = Array.from({ length }, () => pick(alphabet)).join("");
    if (sets.every((set) => [...password].some((char) => set.includes(char)))) return password;
  }
}
