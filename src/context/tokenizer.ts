import { nativeAddon } from "../native";
import type { ContextMessage, TokenEstimate, TokenProfile } from "./types";

const BASE_CHARS_PER_TOKEN = 4;
const EMOJI_TOKENS = 2.5;
const NEWLINE_TOKENS = 1;

const ROLE_TOKEN_OVERHEAD = 4;
const TOOL_CALL_TOKEN_OVERHEAD = 6;
const TOOL_RESULT_TOKEN_OVERHEAD = 3;
export const IMAGE_TOKEN_OVERHEAD = 85;

type ContentMode = "prose" | "code" | "json";
type CharClass =
  | "latin"
  | "cyrillic"
  | "cjk"
  | "code"
  | "json"
  | "base64"
  | "digits"
  | "whitespace";

const CHARS_PER_TOKEN: Record<CharClass, number> = {
  latin: 4,
  cyrillic: 2.4,
  cjk: 1.5,
  code: 3,
  json: 2.3,
  base64: 1.5,
  digits: 3,
  whitespace: 4,
};

interface Span {
  readonly start: number;
  readonly end: number;
}

function scale(profile: TokenProfile): number {
  return profile.charsPerToken > 0 ? profile.charsPerToken / BASE_CHARS_PER_TOKEN : 1;
}

function charsPerToken(charClass: CharClass, profile: TokenProfile): number {
  return CHARS_PER_TOKEN[charClass] * scale(profile);
}

function isAsciiLetter(code: number): boolean {
  return (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
}

function isAsciiDigit(code: number): boolean {
  return code >= 48 && code <= 57;
}

function isBase64Code(code: number): boolean {
  return isAsciiLetter(code) || isAsciiDigit(code) || code === 43 || code === 47 || code === 61;
}

function isBase64Symbol(code: number): boolean {
  return code === 43 || code === 47 || code === 61;
}

function isAsciiPunctuation(code: number): boolean {
  return (
    (code >= 33 && code <= 47) ||
    (code >= 58 && code <= 64) ||
    (code >= 91 && code <= 96) ||
    (code >= 123 && code <= 126)
  );
}

function isStructuralJson(code: number): boolean {
  return (
    code === 123 ||
    code === 125 ||
    code === 91 ||
    code === 93 ||
    code === 34 ||
    code === 58 ||
    code === 44
  );
}

function isCodePunctuation(code: number): boolean {
  return (
    code === 59 ||
    code === 61 ||
    code === 40 ||
    code === 41 ||
    code === 60 ||
    code === 62 ||
    code === 35 ||
    code === 47 ||
    code === 42 ||
    code === 43 ||
    code === 45 ||
    code === 95 ||
    code === 38 ||
    code === 124 ||
    code === 33 ||
    code === 63 ||
    code === 46 ||
    code === 92 ||
    code === 58
  );
}

function isWhitespace(code: number): boolean {
  if (code === 32 || code === 9 || code === 11 || code === 12 || code === 13) return true;
  if (code === 0xa0 || code === 0x1680) return true;
  if (code >= 0x2000 && code <= 0x200a) return true;
  return (
    code === 0x2028 || code === 0x2029 || code === 0x202f || code === 0x205f || code === 0x3000
  );
}

function isCyrillic(code: number): boolean {
  return (
    (code >= 0x0400 && code <= 0x052f) ||
    (code >= 0x1c80 && code <= 0x1c8f) ||
    (code >= 0x2de0 && code <= 0x2dff) ||
    (code >= 0xa640 && code <= 0xa69f)
  );
}

function isCjk(code: number): boolean {
  return (
    (code >= 0x1100 && code <= 0x11ff) ||
    (code >= 0x2e80 && code <= 0x2fff) ||
    (code >= 0x3040 && code <= 0x30ff) ||
    (code >= 0x3400 && code <= 0x4dbf) ||
    (code >= 0x4e00 && code <= 0x9fff) ||
    (code >= 0xac00 && code <= 0xd7af) ||
    (code >= 0xf900 && code <= 0xfaff) ||
    (code >= 0x20000 && code <= 0x3ffff)
  );
}

function isEmoji(code: number): boolean {
  return (
    (code >= 0x1f000 && code <= 0x1f2ff) ||
    (code >= 0x1f300 && code <= 0x1faff) ||
    (code >= 0x2600 && code <= 0x27bf) ||
    (code >= 0x2b00 && code <= 0x2bff)
  );
}

function isEmojiJoiner(code: number): boolean {
  return (
    code === 0xfe0f || code === 0x200d || code === 0x20e3 || (code >= 0x1f3fb && code <= 0x1f3ff)
  );
}

const CLASS_ORDER: readonly CharClass[] = [
  "latin",
  "cyrillic",
  "cjk",
  "code",
  "json",
  "base64",
  "digits",
  "whitespace",
];
const LATIN = 0;
const CYRILLIC = 1;
const CJK = 2;
const CODE = 3;
const JSON_TEXT = 4;
const BASE64 = 5;
const DIGITS = 6;
const WHITESPACE = 7;
const NEWLINE = 8;
const STRUCTURAL_FLAG = 1;
const PUNCTUATION_FLAG = 2;

/** ASCII is almost all of a prompt, so its class comes from one table read per character. */
function asciiClasses(mode: ContentMode): Uint8Array {
  const table = new Uint8Array(128);
  const dense = mode === "code" ? CODE : JSON_TEXT;
  for (let code = 0; code < 128; code += 1) {
    if (code === 10) table[code] = NEWLINE;
    else if (isWhitespace(code)) table[code] = WHITESPACE;
    else if (isAsciiDigit(code)) table[code] = mode === "prose" ? DIGITS : dense;
    else if (isAsciiLetter(code)) table[code] = mode === "prose" ? LATIN : dense;
    else if (isAsciiPunctuation(code)) table[code] = mode === "json" ? JSON_TEXT : CODE;
    else table[code] = LATIN;
  }
  return table;
}

const ASCII_CLASSES: Record<ContentMode, Uint8Array> = {
  prose: asciiClasses("prose"),
  code: asciiClasses("code"),
  json: asciiClasses("json"),
};

const MODE_FLAGS = Uint8Array.from({ length: 128 }, (_, code) => {
  return (
    (isStructuralJson(code) ? STRUCTURAL_FLAG : 0) |
    (isCodePunctuation(code) ? PUNCTUATION_FLAG : 0)
  );
});

const inverseTables = new Map<number, Float64Array>();

/** Tokens per character for every class of one profile, computed once instead of per character. */
function tokensPerChar(profile: TokenProfile): Float64Array {
  let table = inverseTables.get(profile.charsPerToken);
  if (!table) {
    table = Float64Array.from(CLASS_ORDER, (name) => 1 / charsPerToken(name, profile));
    inverseTables.set(profile.charsPerToken, table);
  }
  return table;
}

function detectMode(text: string): ContentMode {
  const trimmed = text.trim();
  if (trimmed.length === 0) return "prose";

  const first = trimmed.charCodeAt(0);
  const last = trimmed.charCodeAt(trimmed.length - 1);
  if ((first === 123 || first === 91) && (last === 125 || last === 93)) return "json";

  let structural = 0;
  let codePunctuation = 0;
  for (let index = 0; index < trimmed.length; index += 1) {
    const code = trimmed.charCodeAt(index);
    if (code >= 128) continue;
    const flags = MODE_FLAGS[code] as number;
    structural += flags & STRUCTURAL_FLAG;
    codePunctuation += flags >> 1;
  }

  if (structural / trimmed.length > 0.18) return "json";
  if (codePunctuation / trimmed.length > 0.08) return "code";
  return "prose";
}

function collectBase64Spans(text: string): Span[] {
  const spans: Span[] = [];
  let start = -1;
  let upper = false;
  let lower = false;
  let digit = false;
  let symbol = false;

  const finish = (end: number): void => {
    if (start >= 0 && end - start >= 40 && ((upper && lower && digit) || symbol)) {
      spans.push({ start, end });
    }
    start = -1;
    upper = false;
    lower = false;
    digit = false;
    symbol = false;
  };

  for (let index = 0; index < text.length; index += 1) {
    const code = text.charCodeAt(index);
    if (!isBase64Code(code)) {
      finish(index);
      continue;
    }
    if (start < 0) start = index;
    if (code >= 65 && code <= 90) upper = true;
    else if (code >= 97 && code <= 122) lower = true;
    else if (isAsciiDigit(code)) digit = true;
    else if (isBase64Symbol(code)) symbol = true;
  }
  finish(text.length);
  return spans;
}

function confidenceFor(length: number, classCount: number, mode: ContentMode): number {
  const lengthFactor = Math.min(1, length / 200);
  let confidence = 0.55 + 0.35 * lengthFactor;
  if (classCount >= 3) confidence -= 0.05;
  if (mode === "json" || mode === "code") confidence += 0.03;
  if (length < 20) confidence -= 0.1;
  return Math.round(Math.min(0.95, Math.max(0.4, confidence)) * 100) / 100;
}

function measure(text: string, profile: TokenProfile): TokenEstimate {
  const native = nativeAddon();
  if (native) return native.estimateTokens(text, profile.charsPerToken);
  const mode = detectMode(text);
  const spans = mode === "prose" ? collectBase64Spans(text) : [];
  const perChar = tokensPerChar(profile);
  const ascii = ASCII_CLASSES[mode];
  const emoji = EMOJI_TOKENS * (BASE_CHARS_PER_TOKEN / Math.max(1, profile.charsPerToken));
  const length = text.length;
  const counts = new Uint32Array(8);
  let newlines = 0;
  let emojis = 0;
  let spanIndex = 0;
  let spanStart = spans[0]?.start ?? Number.POSITIVE_INFINITY;
  let spanEnd = spans[0]?.end ?? Number.POSITIVE_INFINITY;

  for (let index = 0; index < length; ) {
    const unit = text.charCodeAt(index);
    if (unit < 128) {
      const kind = ascii[unit] as number;
      if (kind === NEWLINE) {
        newlines += 1;
      } else if (kind === WHITESPACE) {
        counts[WHITESPACE] = (counts[WHITESPACE] as number) + 1;
      } else {
        while (index >= spanEnd) {
          spanIndex += 1;
          spanStart = spans[spanIndex]?.start ?? Number.POSITIVE_INFINITY;
          spanEnd = spans[spanIndex]?.end ?? Number.POSITIVE_INFINITY;
        }
        const charClass = index >= spanStart ? BASE64 : kind;
        counts[charClass] = (counts[charClass] as number) + 1;
      }
      index += 1;
      continue;
    }

    const code = unit >= 0xd800 && unit <= 0xdbff ? (text.codePointAt(index) ?? unit) : unit;
    index += code > 0xffff ? 2 : 1;
    if (isEmojiJoiner(code)) continue;
    if (isWhitespace(code)) {
      counts[WHITESPACE] = (counts[WHITESPACE] as number) + 1;
      continue;
    }
    if (isEmoji(code)) {
      emojis += 1;
      continue;
    }
    const charClass = isCyrillic(code) ? CYRILLIC : isCjk(code) ? CJK : LATIN;
    counts[charClass] = (counts[charClass] as number) + 1;
  }

  let tokens =
    newlines * NEWLINE_TOKENS +
    (counts[WHITESPACE] as number) * (perChar[WHITESPACE] as number) +
    emojis * emoji;
  let classCount = 0;
  for (let cls = 0; cls < 7; cls += 1) {
    const count = counts[cls] as number;
    if (count > 0 || (cls === CJK && emojis > 0)) classCount += 1;
    if (count > 0) tokens += count * (perChar[cls] as number);
  }
  return {
    tokens: Math.ceil(tokens),
    confidence: confidenceFor(length, classCount, mode),
  };
}

const MEMO_MIN_CHARS = 512;
const MEMO_MAX_ENTRIES = 512;
const MEMO_MAX_CHARS = 8_000_000;
const memo = new Map<string, { charsPerToken: number; estimate: TokenEstimate }>();
let memoChars = 0;

/**
 * A turn measures the same system prompt, tool schemas and history several times, so long texts
 * are remembered: a repeated lookup costs one string hash instead of a pass over every character.
 */
export function estimateTokens(text: string, profile: TokenProfile): TokenEstimate {
  if (text.length === 0) return { tokens: 0, confidence: 1 };
  if (text.length < MEMO_MIN_CHARS || text.length > MEMO_MAX_CHARS) return measure(text, profile);
  const hit = memo.get(text);
  if (hit) {
    memo.delete(text);
    memoChars -= text.length;
    if (hit.charsPerToken === profile.charsPerToken) {
      memo.set(text, hit);
      memoChars += text.length;
      return { ...hit.estimate };
    }
  }
  const estimate = measure(text, profile);
  memo.set(text, { charsPerToken: profile.charsPerToken, estimate });
  memoChars += text.length;
  while (memo.size > MEMO_MAX_ENTRIES || memoChars > MEMO_MAX_CHARS) {
    const oldest = memo.keys().next().value;
    if (oldest === undefined) break;
    memo.delete(oldest);
    memoChars -= oldest.length;
  }
  return { ...estimate };
}

function textOf(value: unknown): string {
  if (value === undefined || value === null) return "";
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value) ?? "";
  } catch {
    return String(value);
  }
}

function imageCount(value: number | undefined): number {
  if (value === undefined || !Number.isFinite(value) || value <= 0) return 0;
  return Math.floor(value);
}

export function estimateMessages(
  messages: readonly ContextMessage[],
  profile: TokenProfile,
): TokenEstimate {
  let tokens = 0;
  let weighted = 0;
  let weight = 0;

  const add = (estimate: TokenEstimate): void => {
    tokens += estimate.tokens;
    weighted += estimate.tokens * estimate.confidence;
    weight += estimate.tokens;
  };
  const addFixed = (amount: number): void => {
    tokens += amount;
    weighted += amount * 0.9;
    weight += amount;
  };

  for (const message of messages) {
    addFixed(ROLE_TOKEN_OVERHEAD);
    add(estimateTokens(message.content, profile));

    if (message.role === "assistant") {
      if (message.reasoning) add(estimateTokens(message.reasoning, profile));
      const toolCalls = message.toolCalls ?? [];
      for (const call of toolCalls) {
        addFixed(TOOL_CALL_TOKEN_OVERHEAD);
        add(estimateTokens(call.name, profile));
        if (call.args !== undefined) add(estimateTokens(textOf(call.args), profile));
      }
      const hasStructuredContent =
        message.content.length > 0 ||
        (message.reasoning !== undefined && message.reasoning.length > 0) ||
        toolCalls.length > 0;
      // Provider replay payloads mirror content, reasoning and tool calls on wire replay;
      // only price providerData when no structured fields were captured.
      if (!hasStructuredContent && message.providerData !== undefined) {
        add(estimateTokens(textOf(message.providerData), profile));
      }
    }

    if (message.role === "tool") {
      addFixed(TOOL_RESULT_TOKEN_OVERHEAD);
      add(estimateTokens(message.name, profile));
    }

    const media = message.role === "user" ? imageCount(message.mediaTokens) : 0;
    const images = imageCount(message.images);
    if (media > 0) addFixed(media);
    else if (images > 0) addFixed(images * IMAGE_TOKEN_OVERHEAD);
  }

  return {
    tokens: Math.ceil(tokens),
    confidence: weight > 0 ? Math.round((weighted / weight) * 100) / 100 : 0.9,
  };
}
