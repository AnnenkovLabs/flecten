import type { LineSpan, Match } from "./match";
import { findExactMatches, indexLineSpans, spanRange } from "./match";

export type FuzzyMatchStrategy =
  | "blockAnchor"
  | "contextAware"
  | "escape"
  | "trimmedBoundary"
  | "whitespace";

/** Single-candidate anchor blocks still need this much middle-line similarity. */
const SINGLE_ANCHOR_SIMILARITY = 0.35;
const MULTI_ANCHOR_SIMILARITY = 0.5;

export interface FuzzyMatchResult {
  matches: Match[];
  strategy: FuzzyMatchStrategy;
}

function collapseSpaces(line: string): string {
  const trimmed = line.trim();
  let out = "";
  let inSpace = false;
  for (let index = 0; index < trimmed.length; index += 1) {
    const ch = trimmed[index] ?? "";
    if (ch === " " || ch === "\t") {
      if (!inSpace) {
        out += " ";
        inSpace = true;
      }
    } else {
      out += ch;
      inSpace = false;
    }
  }
  return out;
}

function unescapeText(text: string): string {
  let out = "";
  let changed = false;
  for (let index = 0; index < text.length; index += 1) {
    const ch = text[index] ?? "";
    if (ch === "\\" && index + 1 < text.length) {
      const next = text[index + 1];
      let mapped: string | undefined;
      if (next === "n") mapped = "\n";
      else if (next === "t") mapped = "\t";
      else if (next === '"') mapped = '"';
      else if (next === "'") mapped = "'";
      else if (next === "\\") mapped = "\\";
      if (mapped !== undefined) {
        if (!changed) {
          out = text.slice(0, index);
          changed = true;
        }
        out += mapped;
        index += 1;
        continue;
      }
    }
    if (changed) out += ch;
  }
  return changed ? out : text;
}

function levenshtein(a: string, b: string): number {
  if (a === b) return 0;
  if (a.length === 0) return b.length;
  if (b.length === 0) return a.length;
  let prev = new Array<number>(b.length + 1);
  let curr = new Array<number>(b.length + 1);
  for (let j = 0; j <= b.length; j += 1) prev[j] = j;
  for (let i = 1; i <= a.length; i += 1) {
    curr[0] = i;
    const ca = a.charCodeAt(i - 1);
    for (let j = 1; j <= b.length; j += 1) {
      const cost = ca === b.charCodeAt(j - 1) ? 0 : 1;
      const del = (prev[j] ?? 0) + 1;
      const ins = (curr[j - 1] ?? 0) + 1;
      const sub = (prev[j - 1] ?? 0) + cost;
      curr[j] = Math.min(del, ins, sub);
    }
    const swap = prev;
    prev = curr;
    curr = swap;
  }
  return prev[b.length] ?? 0;
}

function splitNeedle(oldString: string): { lines: string[]; trailingNewline: boolean } {
  const trailingNewline = oldString.endsWith("\n");
  const raw = trailingNewline ? oldString.slice(0, -1) : oldString;
  return { lines: raw.split("\n"), trailingNewline };
}

function findWhitespaceMatches(
  body: string,
  spans: readonly LineSpan[],
  oldString: string,
): Match[] {
  const { lines: needle, trailingNewline } = splitNeedle(oldString);
  if (needle.length === 0) return [];
  const normNeedle = needle.map(collapseSpaces);
  if (normNeedle.every((line) => line.length === 0)) return [];
  const matches: Match[] = [];
  let line = 0;
  while (line + needle.length <= spans.length) {
    let ok = true;
    for (let offset = 0; offset < needle.length; offset += 1) {
      if (collapseSpaces(spans[line + offset]?.text ?? "") !== normNeedle[offset]) {
        ok = false;
        break;
      }
    }
    if (ok) {
      const range = spanRange(body, spans, line, needle.length, trailingNewline);
      if (range) {
        matches.push(range);
        line += needle.length;
        continue;
      }
    }
    line += 1;
  }
  return matches;
}

function findEscapeMatches(body: string, spans: readonly LineSpan[], oldString: string): Match[] {
  const unescapedOld = unescapeText(oldString);
  if (unescapedOld !== oldString) {
    const direct = findExactMatches(body, unescapedOld);
    if (direct.length > 0) return direct;
  }
  const { lines: needle, trailingNewline } = splitNeedle(oldString);
  if (needle.length === 0) return [];
  const normNeedle = needle.map(unescapeText);
  const matches: Match[] = [];
  let line = 0;
  while (line + needle.length <= spans.length) {
    let ok = true;
    for (let offset = 0; offset < needle.length; offset += 1) {
      if (unescapeText(spans[line + offset]?.text ?? "") !== normNeedle[offset]) {
        ok = false;
        break;
      }
    }
    if (ok) {
      const range = spanRange(body, spans, line, needle.length, trailingNewline);
      if (range) {
        matches.push(range);
        line += needle.length;
        continue;
      }
    }
    line += 1;
  }
  return matches;
}

function findTrimmedBoundaryMatches(
  body: string,
  spans: readonly LineSpan[],
  oldString: string,
): Match[] {
  const { lines: rawNeedle, trailingNewline } = splitNeedle(oldString);
  let start = 0;
  let end = rawNeedle.length;
  while (start < end && (rawNeedle[start] ?? "").trim().length === 0) start += 1;
  while (end > start && (rawNeedle[end - 1] ?? "").trim().length === 0) end -= 1;
  if (start === 0 && end === rawNeedle.length) return [];
  const needle = rawNeedle.slice(start, end);
  if (needle.length === 0) return [];
  const trimmedTrailingNewline = trailingNewline && end === rawNeedle.length;
  const matches: Match[] = [];
  let line = 0;
  while (line + needle.length <= spans.length) {
    let ok = true;
    for (let offset = 0; offset < needle.length; offset += 1) {
      if ((spans[line + offset]?.text ?? "").trimEnd() !== (needle[offset] ?? "").trimEnd()) {
        ok = false;
        break;
      }
    }
    if (ok) {
      const range = spanRange(body, spans, line, needle.length, trimmedTrailingNewline);
      if (range) {
        matches.push(range);
        line += needle.length;
        continue;
      }
    }
    line += 1;
  }
  return matches;
}

export function findContextAwareMatches(
  body: string,
  spans: readonly LineSpan[],
  oldString: string,
): Match[] {
  const { lines: needle, trailingNewline } = splitNeedle(oldString);
  if (needle.length < 3) return [];
  const firstTrimmed = (needle[0] ?? "").trim();
  const lastTrimmed = (needle[needle.length - 1] ?? "").trim();
  if (firstTrimmed.length === 0 || lastTrimmed.length === 0) return [];

  const matches: Match[] = [];
  let line = 0;
  while (line + needle.length <= spans.length) {
    if (
      (spans[line]?.text ?? "").trim() === firstTrimmed &&
      (spans[line + needle.length - 1]?.text ?? "").trim() === lastTrimmed
    ) {
      let interiorTotal = 0;
      let interiorMatched = 0;
      for (let offset = 1; offset < needle.length - 1; offset += 1) {
        const expected = (needle[offset] ?? "").trim();
        const actual = (spans[line + offset]?.text ?? "").trim();
        if (expected.length === 0 && actual.length === 0) continue;
        interiorTotal += 1;
        if (expected === actual) interiorMatched += 1;
      }
      if (interiorTotal === 0 || interiorMatched / interiorTotal >= 0.5) {
        const range = spanRange(body, spans, line, needle.length, trailingNewline);
        if (range) {
          matches.push(range);
          line += needle.length;
          continue;
        }
      }
    }
    line += 1;
  }
  return matches;
}

function blockAnchorSimilarity(
  spans: readonly LineSpan[],
  startLine: number,
  endLine: number,
  needle: readonly string[],
): number {
  const actualCount = endLine - startLine - 1;
  const searchCount = needle.length - 2;
  const linesToCheck = Math.min(actualCount, searchCount);
  if (linesToCheck <= 0) return 1.0;
  let total = 0;
  for (let offset = 1; offset <= linesToCheck; offset += 1) {
    const actual = (spans[startLine + offset]?.text ?? "").trim();
    const expected = (needle[offset] ?? "").trim();
    const maxLen = Math.max(actual.length, expected.length);
    if (maxLen === 0) {
      total += 1;
      continue;
    }
    total += 1 - levenshtein(actual, expected) / maxLen;
  }
  return total / linesToCheck;
}

function findBlockAnchorMatches(
  body: string,
  spans: readonly LineSpan[],
  oldString: string,
): Match[] {
  const { lines: needle, trailingNewline } = splitNeedle(oldString);
  if (needle.length < 3) return [];
  const firstTrimmed = (needle[0] ?? "").trim();
  const lastTrimmed = (needle[needle.length - 1] ?? "").trim();
  if (firstTrimmed.length === 0 || lastTrimmed.length === 0) return [];

  const candidates: Array<{ startLine: number; endLine: number }> = [];
  for (let i = 0; i < spans.length; i += 1) {
    if ((spans[i]?.text ?? "").trim() !== firstTrimmed) continue;
    for (let j = i + 2; j < spans.length; j += 1) {
      if ((spans[j]?.text ?? "").trim() === lastTrimmed) {
        const size = j - i + 1;
        if (size * 2 >= needle.length && size <= needle.length * 2) {
          candidates.push({ startLine: i, endLine: j });
        }
        break;
      }
    }
  }
  if (candidates.length === 0) return [];

  if (candidates.length === 1) {
    const only = candidates[0];
    if (!only) return [];
    const similarity = blockAnchorSimilarity(spans, only.startLine, only.endLine, needle);
    if (similarity >= SINGLE_ANCHOR_SIMILARITY) {
      const range = spanRange(
        body,
        spans,
        only.startLine,
        only.endLine - only.startLine + 1,
        trailingNewline,
      );
      return range ? [range] : [];
    }
    return [];
  }

  let best: { startLine: number; endLine: number } | undefined;
  let bestScore = -1;
  let tied = false;
  for (const candidate of candidates) {
    const score = blockAnchorSimilarity(spans, candidate.startLine, candidate.endLine, needle);
    if (score > bestScore) {
      bestScore = score;
      best = candidate;
      tied = false;
    } else if (score === bestScore) {
      tied = true;
    }
  }
  if (!best || tied || bestScore < MULTI_ANCHOR_SIMILARITY) return [];
  const range = spanRange(
    body,
    spans,
    best.startLine,
    best.endLine - best.startLine + 1,
    trailingNewline,
  );
  return range ? [range] : [];
}

/**
 * OpenCode-style fuzzy fallbacks after the unicode stage: whitespace, escape, trimmedBoundary,
 * then the anchor strategies contextAware and blockAnchor, which need a unique match.
 * Uses indexLineSpans so exact [start, end] offsets preserve CRLF line endings.
 */
export function findFuzzyMatches(
  body: string,
  oldString: string,
  replaceAll = false,
): FuzzyMatchResult | undefined {
  const spans = indexLineSpans(body);

  const whitespace = findWhitespaceMatches(body, spans, oldString);
  if (whitespace.length === 1 || (replaceAll && whitespace.length > 0)) {
    return { matches: whitespace, strategy: "whitespace" };
  }

  const escaped = findEscapeMatches(body, spans, oldString);
  if (escaped.length === 1 || (replaceAll && escaped.length > 0)) {
    return { matches: escaped, strategy: "escape" };
  }

  const trimmed = findTrimmedBoundaryMatches(body, spans, oldString);
  if (trimmed.length === 1 || (replaceAll && trimmed.length > 0)) {
    return { matches: trimmed, strategy: "trimmedBoundary" };
  }

  if (!replaceAll) {
    const contextAware = findContextAwareMatches(body, spans, oldString);
    if (contextAware.length === 1) {
      return { matches: contextAware, strategy: "contextAware" };
    }

    const blockAnchor = findBlockAnchorMatches(body, spans, oldString);
    if (blockAnchor.length === 1) {
      return { matches: blockAnchor, strategy: "blockAnchor" };
    }
  }

  return undefined;
}
