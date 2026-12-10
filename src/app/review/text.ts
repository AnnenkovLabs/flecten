/** String helpers for review data. No regular expressions: the product rules forbid them. */

const SPACE = new Set([" ", "\t", "\r", "\n", "\f", "\v"]);

/** Collapses every whitespace run to one space and trims, so quotes compare by content. */
export function squash(text: string): string {
  let out = "";
  let gap = false;
  for (const char of text) {
    if (SPACE.has(char)) {
      gap = out.length > 0;
      continue;
    }
    if (gap) out += " ";
    gap = false;
    out += char;
  }
  return out;
}

function isWordChar(char: string): boolean {
  if (char >= "a" && char <= "z") return true;
  if (char >= "0" && char <= "9") return true;
  return char === "_" || char > "\u007f";
}

/** Lower-cased words of a text, for a cheap similarity between two findings. */
export function wordSet(text: string): Set<string> {
  const words = new Set<string>();
  let word = "";
  for (const char of text.toLowerCase()) {
    if (isWordChar(char)) {
      word += char;
      continue;
    }
    if (word.length > 2) words.add(word);
    word = "";
  }
  if (word.length > 2) words.add(word);
  return words;
}

/** Jaccard similarity of two word sets, from 0 to 1. */
export function similarity(left: Set<string>, right: Set<string>): number {
  if (left.size === 0 || right.size === 0) return 0;
  let shared = 0;
  for (const word of left) {
    if (right.has(word)) shared += 1;
  }
  return shared / (left.size + right.size - shared);
}

/** Cuts a text to `limit` characters and says so, instead of dropping the tail silently. */
export function clip(text: string, limit: number): string {
  if (text.length <= limit) return text;
  return `${text.slice(0, limit)}\n[truncated: ${text.length - limit} more characters]`;
}

/** A code fence longer than any backtick run inside `text`, so data cannot close it early. */
export function fence(text: string, language = ""): string {
  let longest = 0;
  let run = 0;
  for (const char of text) {
    run = char === "`" ? run + 1 : 0;
    if (run > longest) longest = run;
  }
  const ticks = "`".repeat(Math.max(3, longest + 1));
  return `${ticks}${language}\n${text}\n${ticks}`;
}

/** Lines of a file without line terminators; a final newline does not add an empty line. */
export function splitLines(text: string): string[] {
  const lines = text.split("\n");
  if (lines[lines.length - 1] === "") lines.pop();
  return lines.map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
}
