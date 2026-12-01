export interface RepetitionLoopHit {
  readonly kind: "character" | "substring" | "word" | "sentence";
  readonly unit: string;
  readonly repeats: number;
  readonly span: number;
}

export class RepetitionLoopError extends Error {
  readonly hit: RepetitionLoopHit;
  readonly channel: "output" | "reasoning";

  constructor(hit: RepetitionLoopHit, channel: "output" | "reasoning") {
    super(formatRepetitionLoop(hit, channel));
    this.name = "RepetitionLoopError";
    this.hit = hit;
    this.channel = channel;
  }
}

const WINDOW_CHARS = 4096;
const CHECK_STEP = 24;
const MAX_CHAR_PERIOD = 1024;
const MAX_WORDS = 256;
const MAX_WORD_PERIOD = 64;

function isWhitespace(code: number): boolean {
  return (
    code === 32 ||
    code === 9 ||
    code === 10 ||
    code === 13 ||
    code === 160 ||
    code === 0x2028 ||
    code === 0x2029
  );
}

function isDigit(code: number): boolean {
  return code >= 48 && code <= 57;
}

function isLetter(ch: string, code: number): boolean {
  if ((code >= 65 && code <= 90) || (code >= 97 && code <= 122)) return true;
  if (ch.toLowerCase() !== ch.toUpperCase()) return true;
  return (
    (code >= 0x0590 && code <= 0x06ff) ||
    (code >= 0x0900 && code <= 0x0e7f) ||
    (code >= 0x3040 && code <= 0x30ff) ||
    (code >= 0x3400 && code <= 0x9fff) ||
    (code >= 0xac00 && code <= 0xd7af)
  );
}

type UnitKind = "formatting" | "digits" | "text";

function classifyUnit(unit: string): UnitKind {
  let hasLetter = false;
  let hasDigit = false;
  for (let i = 0; i < unit.length; i += 1) {
    const code = unit.charCodeAt(i);
    if (isDigit(code)) {
      hasDigit = true;
      continue;
    }
    if (!isWhitespace(code) && isLetter(unit[i] ?? "", code)) {
      hasLetter = true;
      break;
    }
  }
  if (hasLetter) return "text";
  return hasDigit ? "digits" : "formatting";
}

function meetsCharThreshold(period: number, repeats: number, unitKind: UnitKind): boolean {
  const span = period * repeats;
  if (unitKind === "formatting") return span >= 256;
  if (unitKind === "digits") return repeats >= 24 && span >= 96;
  if (period === 1) return repeats >= 32;
  if (period <= 3) return repeats >= 16 && span >= 36;
  if (period <= 24) return repeats >= 10 && span >= 48;
  if (period <= 47) return repeats >= 6;
  return repeats >= 6;
}

function detectCharRepetition(window: string): RepetitionLoopHit | undefined {
  const length = window.length;
  if (length < 32) return undefined;
  const maxPeriod = Math.min(MAX_CHAR_PERIOD, Math.floor(length / 4));
  const last = window.charCodeAt(length - 1);
  const prev = window.charCodeAt(length - 2);

  for (let period = 1; period <= maxPeriod; period += 1) {
    if (window.charCodeAt(length - 1 - period) !== last) continue;
    if (period >= 2 && window.charCodeAt(length - 2 - period) !== prev) continue;

    let matched = 0;
    const maxMatched = length - period;
    while (
      matched < maxMatched &&
      window.charCodeAt(length - 1 - matched) === window.charCodeAt(length - 1 - period - matched)
    ) {
      matched += 1;
    }
    const repeats = Math.floor(matched / period) + 1;
    if (repeats < 4) continue;

    const unit = window.slice(length - period);
    const unitKind = classifyUnit(unit);
    if (!meetsCharThreshold(period, repeats, unitKind)) continue;

    const kind: RepetitionLoopHit["kind"] =
      period === 1 ? "character" : period <= 24 ? "substring" : "sentence";
    return { kind, unit, repeats, span: period * repeats };
  }
  return undefined;
}

function extractWords(window: string): string[] {
  const words: string[] = [];
  let start = -1;
  for (let i = 0; i < window.length; i += 1) {
    const ch = window[i] ?? "";
    const code = window.charCodeAt(i);
    const wordChar = isDigit(code) || (!isWhitespace(code) && isLetter(ch, code));
    if (wordChar) {
      if (start === -1) start = i;
    } else if (start !== -1) {
      words.push(window.slice(start, i).toLowerCase());
      start = -1;
    }
  }
  if (start !== -1) words.push(window.slice(start).toLowerCase());
  return words.length > MAX_WORDS ? words.slice(-MAX_WORDS) : words;
}

function hasAnyLetter(words: readonly string[]): boolean {
  for (const word of words) {
    if (classifyUnit(word) === "text") return true;
  }
  return false;
}

function detectWordRepetition(window: string): RepetitionLoopHit | undefined {
  const words = extractWords(window);
  const count = words.length;
  if (count < 12) return undefined;
  const maxPeriod = Math.min(MAX_WORD_PERIOD, Math.floor(count / 4));
  const last = words[count - 1];

  for (let period = 1; period <= maxPeriod; period += 1) {
    if (words[count - 1 - period] !== last) continue;
    let matched = 0;
    const maxMatched = count - period;
    while (
      matched < maxMatched &&
      words[count - 1 - matched] === words[count - 1 - period - matched]
    ) {
      matched += 1;
    }
    const repeats = Math.floor(matched / period) + 1;
    const needed = period === 1 ? 12 : period <= 4 ? 8 : 6;
    if (repeats < needed) continue;

    const slice = words.slice(count - period);
    if (!hasAnyLetter(slice)) continue;

    return {
      kind: period <= 2 ? "word" : "sentence",
      unit: slice.join(" "),
      repeats,
      span: period * repeats,
    };
  }
  return undefined;
}

export function detectRepetitionLoop(text: string): RepetitionLoopHit | undefined {
  const window = text.length > WINDOW_CHARS ? text.slice(-WINDOW_CHARS) : text;
  return detectCharRepetition(window) ?? detectWordRepetition(window);
}

export function formatRepetitionLoop(
  hit: RepetitionLoopHit,
  channel: "output" | "reasoning",
): string {
  const preview = hit.unit.replaceAll("\n", "\\n").replaceAll("\r", "\\r").slice(0, 60);
  return `Stopped ${channel} repetition doom loop (${hit.kind} "${preview}" repeated ${hit.repeats} times).`;
}

/**
 * Streaming repetition doom-loop detector over a bounded trailing window.
 * Catches degenerate character runs, repeated particles/substrings, repeated words,
 * and repeated sentences/clauses so the caller can abort the provider stream immediately.
 */
export class RepetitionGuard {
  #tail = "";
  #pending = 0;
  #hit: RepetitionLoopHit | undefined;

  get hit(): RepetitionLoopHit | undefined {
    return this.#hit;
  }

  push(delta: string): RepetitionLoopHit | undefined {
    if (this.#hit || delta.length === 0) return this.#hit;
    this.#tail += delta;
    if (this.#tail.length > WINDOW_CHARS) {
      this.#tail = this.#tail.slice(-WINDOW_CHARS);
    }
    this.#pending += delta.length;
    if (this.#tail.length < 32 || this.#pending < CHECK_STEP) return undefined;
    this.#pending = 0;
    this.#hit = detectRepetitionLoop(this.#tail);
    return this.#hit;
  }

  finish(): RepetitionLoopHit | undefined {
    if (this.#hit || this.#tail.length < 32) return this.#hit;
    this.#hit = detectRepetitionLoop(this.#tail);
    return this.#hit;
  }
}
