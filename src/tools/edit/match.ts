import { diffText } from "../util/diff";
import { stripHashlinePrefix } from "../util/hashline";
import { normalizeUnicodePunctuation, splitIndent } from "../util/text-normalize";
import { type FuzzyMatchStrategy, findFuzzyMatches } from "./fuzzy";

export interface Match {
  start: number;
  end: number;
  ending: "\n" | "\r\n";
}

export type MatchStrategy = "exact" | "trimEnd" | "indent" | "unicode" | FuzzyMatchStrategy;

export interface EditMatchResult {
  matches: Match[];
  newString: string;
  strategy: MatchStrategy;
}

export interface LineSpan {
  text: string;
  start: number;
  end: number;
  ending: "\n" | "\r\n";
}

export function splitBom(text: string): { bom: boolean; body: string } {
  return text.startsWith("\uFEFF")
    ? { bom: true, body: text.slice(1) }
    : { bom: false, body: text };
}

export function normalizeEndings(text: string): string {
  return text.replaceAll("\r\n", "\n");
}

function lineEndingAt(body: string, offset: number): "\n" | "\r\n" {
  const newline = body.indexOf("\n", offset);
  if (newline > 0 && body[newline - 1] === "\r") return "\r\n";
  if (newline < 0 && body.includes("\r\n")) return "\r\n";
  return "\n";
}

export function lineNumberAt(body: string, offset: number): number {
  let line = 1;
  for (let index = 0; index < offset && index < body.length; index += 1) {
    if (body[index] === "\n") line += 1;
  }
  return line;
}

function stripReadLinePrefix(line: string): string | undefined {
  const unhashed = stripHashlinePrefix(line);
  if (unhashed !== line) return unhashed;
  let index = 0;
  while (index < line.length && line[index] === " ") index += 1;
  const digitStart = index;
  while (index < line.length) {
    const ch = line[index] ?? "";
    if (ch >= "0" && ch <= "9") index += 1;
    else break;
  }
  if (index === digitStart || line[index] !== ":") return undefined;
  return line[index + 1] === " " ? line.slice(index + 2) : line.slice(index + 1);
}

function hasLineNumberPrefixes(body: string, oldString: string): boolean {
  const oldLines = oldString.split("\n");
  const stripped = oldLines.map(stripReadLinePrefix);
  if (!stripped.every((entry): entry is string => entry !== undefined)) return false;
  const candidate = stripped.join("\n");
  return candidate.length > 0 && findExactMatches(body, candidate).length > 0;
}

function formatHintLines(lines: readonly string[], from: number, to: number): string {
  return lines
    .slice(from, to)
    .map((line, offset) => {
      const clipped = line.length > 200 ? `${line.slice(0, 200)}...` : line;
      return `${from + offset + 1}: ${clipped}`;
    })
    .join("\n");
}

export function mismatchHint(body: string, oldString: string, newString?: string): string {
  if (hasLineNumberPrefixes(body, oldString)) {
    return ' Hint: remove the "N: " line-number prefixes copied from read output.';
  }
  if (
    newString !== undefined &&
    newString.trim().length >= 20 &&
    findExactMatches(body, newString).length > 0
  ) {
    return " Hint: newString is already present in the file; this edit may already be applied.";
  }
  const oldLines = oldString.split("\n");
  const keyed: Array<{ offset: number; trimmed: string }> = [];
  for (let i = 0; i < oldLines.length; i += 1) {
    const trimmed = (oldLines[i] ?? "").trim();
    if (trimmed.length >= 4) keyed.push({ offset: i, trimmed });
  }
  if (keyed.length === 0) return "";
  const bodyLines = normalizeEndings(body).split("\n");
  const votes = new Map<number, number>();
  for (let index = 0; index < bodyLines.length; index += 1) {
    const candidate = (bodyLines[index] ?? "").trim();
    if (candidate.length < 4) continue;
    for (const entry of keyed) {
      if (candidate !== entry.trimmed) continue;
      const start = Math.max(0, index - entry.offset);
      votes.set(start, (votes.get(start) ?? 0) + 1);
    }
  }
  let bestStart = -1;
  let bestVotes = 0;
  for (const [start, count] of votes) {
    if (count > bestVotes) {
      bestVotes = count;
      bestStart = start;
    }
  }
  const threshold = Math.ceil(keyed.length * 0.5);
  if (bestStart < 0 || bestVotes < threshold) return "";
  const from = Math.max(0, bestStart - 2);
  const to = Math.min(bodyLines.length, bestStart + Math.min(12, Math.max(oldLines.length + 2, 8)));
  return ` Hint: closest match is around line ${bestStart + 1}; check exact indentation and surrounding lines:\n\n${formatHintLines(bodyLines, from, to)}`;
}

function matchEnding(body: string, start: number, end: number): "\n" | "\r\n" {
  const text = body.slice(start, end);
  if (text.includes("\r\n")) return "\r\n";
  if (text.includes("\n")) return "\n";
  return lineEndingAt(body, end);
}

/** End of `needle` matched at `start`, where each "\n" also matches "\r\n"; -1 on a mismatch. */
function matchEnd(body: string, needle: string, start: number): number {
  let at = start;
  for (const char of needle) {
    if (char === "\n" && body[at] === "\r" && body[at + 1] === "\n") at += 2;
    else if (body.startsWith(char, at)) at += char.length;
    else return -1;
  }
  return at;
}

/** Next offset where a match can begin: the literal text before the first newline, or a newline. */
function nextCandidate(body: string, head: string, from: number): number {
  if (head.length > 0) return body.indexOf(head, from);
  const newline = body.indexOf("\n", from);
  return newline > from && body[newline - 1] === "\r" ? newline - 1 : newline;
}

/** Non-overlapping matches from left to right, the way a global search would find them. */
export function findExactMatches(body: string, oldString: string): Match[] {
  const newline = oldString.indexOf("\n");
  const head = newline < 0 ? oldString : oldString.slice(0, newline);
  const matches: Match[] = [];
  let from = 0;
  while (from <= body.length) {
    const start = nextCandidate(body, head, from);
    if (start < 0) break;
    const end = matchEnd(body, oldString, start);
    if (end < 0) {
      from = start + 1;
      continue;
    }
    matches.push({ start, end, ending: matchEnding(body, start, end) });
    from = end;
  }
  return matches;
}

export function indexLineSpans(body: string): LineSpan[] {
  const spans: LineSpan[] = [];
  let start = 0;
  while (start <= body.length) {
    const nl = body.indexOf("\n", start);
    if (nl < 0) {
      spans.push({
        text: body.slice(start),
        start,
        end: body.length,
        ending: body.includes("\r\n") ? "\r\n" : "\n",
      });
      break;
    }
    const cr = nl > start && body[nl - 1] === "\r";
    spans.push({
      text: body.slice(start, cr ? nl - 1 : nl),
      start,
      end: cr ? nl - 1 : nl,
      ending: cr ? "\r\n" : "\n",
    });
    start = nl + 1;
    if (start === body.length) {
      spans.push({ text: "", start, end: start, ending: cr ? "\r\n" : "\n" });
      break;
    }
  }
  return spans;
}

export function spanRange(
  body: string,
  spans: readonly LineSpan[],
  fromLine: number,
  lineCount: number,
  trailingNewline: boolean,
): Match | undefined {
  const first = spans[fromLine];
  const last = spans[fromLine + lineCount - 1];
  if (!first || !last) return undefined;
  let end = last.end;
  if (trailingNewline) {
    if (body[end] === "\r" && body[end + 1] === "\n") end += 2;
    else if (body[end] === "\n") end += 1;
    else return undefined;
  }
  return { start: first.start, end, ending: matchEnding(body, first.start, end) };
}

function findTrimEndLineMatches(body: string, oldString: string): Match[] {
  const trailingNewline = oldString.endsWith("\n");
  const needleLines = (trailingNewline ? oldString.slice(0, -1) : oldString).split("\n");
  if (needleLines.length === 0) return [];
  const spans = indexLineSpans(body);
  const matches: Match[] = [];
  let line = 0;
  while (line + needleLines.length <= spans.length) {
    let ok = true;
    for (let offset = 0; offset < needleLines.length; offset += 1) {
      if ((spans[line + offset]?.text ?? "").trimEnd() !== (needleLines[offset] ?? "").trimEnd()) {
        ok = false;
        break;
      }
    }
    if (ok) {
      const range = spanRange(body, spans, line, needleLines.length, trailingNewline);
      if (range) {
        matches.push(range);
        line += needleLines.length;
        continue;
      }
    }
    line += 1;
  }
  return matches;
}

interface IndentTransform {
  kind: "add" | "remove" | "replace";
  from: string;
  to: string;
}

function uniformIndentTransform(
  spans: readonly LineSpan[],
  fromLine: number,
  needleLines: readonly string[],
): IndentTransform | undefined {
  let transform: IndentTransform | undefined;
  let nonEmpty = 0;
  let maxContent = 0;
  for (let offset = 0; offset < needleLines.length; offset += 1) {
    const actual = spans[fromLine + offset]?.text ?? "";
    const expected = needleLines[offset] ?? "";
    if (actual.trim().length === 0 && expected.trim().length === 0) continue;
    const actualParts = splitIndent(actual);
    const expectedParts = splitIndent(expected);
    const trimmed = actualParts.rest.trimEnd();
    if (trimmed !== expectedParts.rest.trimEnd()) return undefined;
    nonEmpty += 1;
    if (trimmed.length > maxContent) maxContent = trimmed.length;
    let current: IndentTransform;
    if (actualParts.indent.startsWith(expectedParts.indent)) {
      current = {
        kind: "add",
        from: "",
        to: actualParts.indent.slice(expectedParts.indent.length),
      };
    } else if (expectedParts.indent.startsWith(actualParts.indent)) {
      current = {
        kind: "remove",
        from: expectedParts.indent.slice(actualParts.indent.length),
        to: "",
      };
    } else {
      current = { kind: "replace", from: expectedParts.indent, to: actualParts.indent };
    }
    if (transform === undefined) {
      transform = current;
    } else if (
      transform.kind !== current.kind ||
      transform.from !== current.from ||
      transform.to !== current.to
    ) {
      return undefined;
    }
  }
  if (nonEmpty === 0 || maxContent < 4) return undefined;
  return transform;
}

function reindentText(text: string, transform: IndentTransform): string {
  const trailingNewline = text.endsWith("\n");
  const lines = (trailingNewline ? text.slice(0, -1) : text).split("\n");
  const adjusted = lines.map((line) => {
    if (line.trim().length === 0) return line;
    if (transform.kind === "add") return `${transform.to}${line}`;
    if (transform.kind === "remove") {
      return line.startsWith(transform.from) ? line.slice(transform.from.length) : line;
    }
    return line.startsWith(transform.from)
      ? `${transform.to}${line.slice(transform.from.length)}`
      : line;
  });
  return adjusted.join("\n") + (trailingNewline ? "\n" : "");
}

function findIndentBlockMatches(
  body: string,
  oldString: string,
  newString: string,
): { matches: Match[]; newString: string } | undefined {
  const trailingNewline = oldString.endsWith("\n");
  const needleLines = (trailingNewline ? oldString.slice(0, -1) : oldString).split("\n");
  if (needleLines.length === 0) return undefined;
  const spans = indexLineSpans(body);
  const found: Array<{ match: Match; transform: IndentTransform }> = [];
  let line = 0;
  while (line + needleLines.length <= spans.length) {
    const transform = uniformIndentTransform(spans, line, needleLines);
    if (transform) {
      const range = spanRange(body, spans, line, needleLines.length, trailingNewline);
      if (range) {
        found.push({ match: range, transform });
        line += needleLines.length;
        continue;
      }
    }
    line += 1;
  }
  if (found.length === 0) return undefined;
  if (found.length === 1 && found[0]) {
    return { matches: [found[0].match], newString: reindentText(newString, found[0].transform) };
  }
  return { matches: found.map((entry) => entry.match), newString };
}

/**
 * RL-native safe match cascade:
 * 1. Exact CRLF-agnostic match
 * 2. Line-aligned trailing-whitespace match
 * 3. Uniform-indentation-shifted block match (auto-aligns newString when unique; reports ambiguity when multiple)
 * 4. Unicode smart-punctuation normalized match
 * 5. Fuzzy fallbacks from ./fuzzy (whitespace, escapes, blank boundaries, line anchors)
 */
export function findEditMatches(
  body: string,
  oldString: string,
  newString: string,
  replaceAll: boolean,
): EditMatchResult {
  const exact = findExactMatches(body, oldString);
  if (exact.length > 0) return { matches: exact, newString, strategy: "exact" };

  if (hasLineNumberPrefixes(body, oldString)) {
    return { matches: [], newString, strategy: "exact" };
  }

  const trimEnd = findTrimEndLineMatches(body, oldString);
  if (trimEnd.length > 0) return { matches: trimEnd, newString, strategy: "trimEnd" };

  if (!replaceAll) {
    const indented = findIndentBlockMatches(body, oldString, newString);
    if (indented) {
      return { matches: indented.matches, newString: indented.newString, strategy: "indent" };
    }
  }

  const normBody = normalizeUnicodePunctuation(body);
  const normOld = normalizeUnicodePunctuation(oldString);
  if ((normBody !== body || normOld !== oldString) && normBody.length === body.length) {
    const normalized = findExactMatches(normBody, normOld);
    if (normalized.length > 0) {
      return { matches: normalized, newString, strategy: "unicode" };
    }
  }

  const fuzzy = findFuzzyMatches(body, oldString, replaceAll);
  if (fuzzy) {
    return { matches: fuzzy.matches, newString, strategy: fuzzy.strategy };
  }

  return { matches: [], newString, strategy: "exact" };
}

export function withEndings(
  source: string,
  text: string,
  fallback: "\n" | "\r\n",
): string | undefined {
  const endings = source
    .split("\n")
    .slice(0, -1)
    .map((line) => (line.endsWith("\r") ? "\r\n" : "\n"));
  if (!endings.includes("\n") || !endings.includes("\r\n")) {
    return fallback === "\r\n" ? text.replaceAll("\n", "\r\n") : text;
  }
  // ponytail: reuse the bounded line diff; oversized mixed regions need smaller exact edits.
  const diff = diffText(source, text);
  if (diff.hunks.length === 0 && (diff.add !== 0 || diff.del !== 0)) return undefined;
  const contexts = new Map<number, number>();
  const added = new Set<number>();
  let removed: number[] = [];
  let inserted: number[] = [];
  const alignChanged = (): void => {
    inserted.forEach((line, index) => {
      const original = removed[index];
      if (original !== undefined) contexts.set(line, original);
    });
    removed = [];
    inserted = [];
  };
  for (const line of diff.hunks.flatMap((hunk) => hunk.lines)) {
    if (line.kind === "ctx" && line.oldLine !== null && line.newLine !== null) {
      alignChanged();
      contexts.set(line.newLine - 1, line.oldLine - 1);
    } else if (line.kind === "del" && line.oldLine !== null) removed.push(line.oldLine - 1);
    else if (line.kind === "add" && line.newLine !== null) {
      added.add(line.newLine - 1);
      inserted.push(line.newLine - 1);
    }
  }
  alignChanged();
  let shift = 0;
  return text
    .split("\n")
    .map((line, index, lines) => {
      const original = contexts.get(index);
      if (original !== undefined) shift = original - index;
      const ending =
        original === undefined && added.has(index)
          ? fallback
          : (endings[index + shift] ?? fallback);
      return index === lines.length - 1 ? line : line + ending;
    })
    .join("");
}
