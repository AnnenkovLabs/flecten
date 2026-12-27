export type VoiceState = "idle" | "requesting" | "listening" | "processing" | "error";

const OPENING_PUNCTUATION = "([{«\"'";
const TRAILING_PUNCTUATION = ",.!?;:…)]}»";

export function insertTranscript(
  text: string,
  caret: number,
  transcript: string,
): { text: string; caret: number } {
  const clean = transcript.trim();
  const at = Math.max(0, Math.min(caret, text.length));
  if (clean.length === 0) return { text, caret: at };

  const before = text.slice(0, at);
  const after = text.slice(at);
  const prefix = needsSpaceBefore(before) && !unspacedJoint(before, clean) ? " " : "";
  const suffix = needsSpaceAfter(after) && !unspacedJoint(clean, after) ? " " : "";
  return {
    text: `${before}${prefix}${clean}${suffix}${after}`,
    caret: before.length + prefix.length + clean.length,
  };
}

function needsSpaceBefore(before: string): boolean {
  const last = before.charAt(before.length - 1);
  return last.length > 0 && !isWhitespace(last) && !OPENING_PUNCTUATION.includes(last);
}

function needsSpaceAfter(after: string): boolean {
  const first = after.charAt(0);
  return first.length > 0 && !isWhitespace(first) && !TRAILING_PUNCTUATION.includes(first);
}

/** Japanese and Chinese put no space between words, whichever side of the joint they are on. */
function unspacedJoint(left: string, right: string): boolean {
  return (
    isUnspaced(Array.from(left.slice(-2)).at(-1)) || isUnspaced(Array.from(right.slice(0, 2))[0])
  );
}

/** CJK punctuation and kana, Han, fullwidth forms. Korean spaces its words and is not here. */
function isUnspaced(char: string | undefined): boolean {
  const code = char?.codePointAt(0) ?? 0;
  return (
    (code >= 0x3000 && code <= 0x30ff) ||
    (code >= 0x3400 && code <= 0x9fff) ||
    (code >= 0xf900 && code <= 0xfaff) ||
    (code >= 0xff00 && code <= 0xff60) ||
    (code >= 0x20000 && code <= 0x3ffff)
  );
}

function isWhitespace(char: string): boolean {
  return char === " " || char === "\n" || char === "\t";
}
