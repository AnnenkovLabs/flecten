import { normalizeUnicodePunctuation, splitIndent } from "../util/text-normalize";
import type { Hunk } from "./parse";

type LineComparator = (actual: string, expected: string) => boolean;

interface IndentShift {
  kind: "add" | "remove" | "replace";
  from: string;
  to: string;
}

function findSequence(
  lines: readonly string[],
  expected: readonly string[],
  from: number,
  eof: boolean,
  compare: LineComparator,
): number {
  if (expected.length === 0 || expected.length > lines.length) return -1;
  const checkAt = (start: number): boolean => {
    if (start < 0 || start + expected.length > lines.length) return false;
    for (let offset = 0; offset < expected.length; offset += 1) {
      if (!compare(lines[start + offset] ?? "", expected[offset] ?? "")) return false;
    }
    return true;
  };
  if (eof) {
    const eofStart = lines.length - expected.length;
    if (eofStart >= from && checkAt(eofStart)) return eofStart;
  }
  for (let start = from; start + expected.length <= lines.length; start += 1) {
    if (checkAt(start)) return start;
  }
  return -1;
}

function findAnchorLine(lines: readonly string[], anchor: string, from: number): number {
  const comparators: LineComparator[] = [
    (actual, target) => actual === target,
    (actual, target) => actual.trimEnd() === target.trimEnd(),
    (actual, target) => actual.trim() === target.trim(),
    (actual, target) =>
      normalizeUnicodePunctuation(actual.trim()) === normalizeUnicodePunctuation(target.trim()),
  ];
  for (const compare of comparators) {
    for (let index = from; index < lines.length; index += 1) {
      if (compare(lines[index] ?? "", anchor)) return index;
    }
  }
  for (const compare of comparators) {
    for (let index = 0; index < from && index < lines.length; index += 1) {
      if (compare(lines[index] ?? "", anchor)) return index;
    }
  }
  return -1;
}

function detectUniformIndent(
  actualSlice: readonly string[],
  expected: readonly string[],
): IndentShift | undefined {
  let shift: IndentShift | undefined;
  let sawNonEmpty = false;
  for (let index = 0; index < expected.length; index += 1) {
    const actualLine = actualSlice[index] ?? "";
    const expectedLine = expected[index] ?? "";
    if (actualLine.trim().length === 0 && expectedLine.trim().length === 0) continue;
    sawNonEmpty = true;
    const actualParts = splitIndent(actualLine);
    const expectedParts = splitIndent(expectedLine);
    if (actualParts.rest.trimEnd() !== expectedParts.rest.trimEnd()) return undefined;
    let current: IndentShift;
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
    if (shift === undefined) {
      shift = current;
    } else if (
      shift.kind !== current.kind ||
      shift.from !== current.from ||
      shift.to !== current.to
    ) {
      return undefined;
    }
  }
  return sawNonEmpty ? shift : undefined;
}

function applyIndentShift(line: string, shift: IndentShift): string {
  if (line.trim().length === 0) return line;
  if (shift.kind === "add") return `${shift.to}${line}`;
  if (shift.kind === "remove") {
    return line.startsWith(shift.from) ? line.slice(shift.from.length) : line;
  }
  return line.startsWith(shift.from) ? `${shift.to}${line.slice(shift.from.length)}` : line;
}

function findUniqueIndentMatch(
  lines: readonly string[],
  expected: readonly string[],
  from: number,
  eof: boolean,
): { at: number; shift: IndentShift } | undefined {
  const candidates: Array<{ at: number; shift: IndentShift }> = [];
  const tryStart = (start: number): void => {
    const shift = detectUniformIndent(lines.slice(start, start + expected.length), expected);
    if (shift) candidates.push({ at: start, shift });
  };
  if (eof) {
    const eofStart = lines.length - expected.length;
    if (eofStart >= from) tryStart(eofStart);
    if (candidates.length === 1) return candidates[0];
    candidates.length = 0;
  }
  for (let start = from; start + expected.length <= lines.length; start += 1) {
    tryStart(start);
    if (candidates.length > 1) return undefined;
  }
  return candidates.length === 1 ? candidates[0] : undefined;
}

function locateHunk(
  lines: readonly string[],
  expected: readonly string[],
  replacement: readonly string[],
  from: number,
  eof: boolean,
): { at: number; replacement: string[] } | undefined {
  const exact = findSequence(lines, expected, from, eof, (a, b) => a === b);
  if (exact >= 0) return { at: exact, replacement: [...replacement] };

  const trimEnd = findSequence(lines, expected, from, eof, (a, b) => a.trimEnd() === b.trimEnd());
  if (trimEnd >= 0) return { at: trimEnd, replacement: [...replacement] };

  const shifted = findUniqueIndentMatch(lines, expected, from, eof);
  if (shifted) {
    return {
      at: shifted.at,
      replacement: replacement.map((line) => applyIndentShift(line, shifted.shift)),
    };
  }

  const unicode = findSequence(
    lines,
    expected,
    from,
    eof,
    (a, b) => normalizeUnicodePunctuation(a.trimEnd()) === normalizeUnicodePunctuation(b.trimEnd()),
  );
  if (unicode >= 0) return { at: unicode, replacement: [...replacement] };

  return undefined;
}

interface AppliedSpan {
  start: number;
  end: number;
}

type OutOfOrderResult =
  | { status: "found"; at: number; replacement: string[] }
  | { status: "ambiguous"; positions: number[] }
  | { status: "none" };

function overlapsApplied(start: number, length: number, applied: readonly AppliedSpan[]): boolean {
  const end = start + length;
  for (const span of applied) {
    if (span.start === span.end) {
      if (start < span.start && end > span.start) return true;
    } else if (start < span.end && end > span.start) {
      return true;
    }
  }
  return false;
}

function recordAppliedSpan(
  applied: AppliedSpan[],
  at: number,
  deletedCount: number,
  insertedCount: number,
): void {
  const delta = insertedCount - deletedCount;
  const oldEnd = at + deletedCount;
  for (const span of applied) {
    if (span.start >= oldEnd) {
      span.start += delta;
      span.end += delta;
    }
  }
  applied.push({ start: at, end: at + insertedCount });
}

function collectSequenceInRange(
  lines: readonly string[],
  expected: readonly string[],
  limitExclusive: number,
  applied: readonly AppliedSpan[],
  compare: LineComparator,
): number[] {
  if (expected.length === 0 || expected.length > lines.length) return [];
  const hits: number[] = [];
  const maxStart = Math.min(limitExclusive - 1, lines.length - expected.length);
  for (let start = 0; start <= maxStart; start += 1) {
    if (overlapsApplied(start, expected.length, applied)) continue;
    let ok = true;
    for (let offset = 0; offset < expected.length; offset += 1) {
      if (!compare(lines[start + offset] ?? "", expected[offset] ?? "")) {
        ok = false;
        break;
      }
    }
    if (ok) hits.push(start);
  }
  return hits;
}

function findOutOfOrderHunk(
  lines: readonly string[],
  expected: readonly string[],
  replacement: readonly string[],
  limitExclusive: number,
  applied: readonly AppliedSpan[],
): OutOfOrderResult {
  const comparators: LineComparator[] = [(a, b) => a === b, (a, b) => a.trimEnd() === b.trimEnd()];
  for (const compare of comparators) {
    const hits = collectSequenceInRange(lines, expected, limitExclusive, applied, compare);
    if (hits.length === 1 && hits[0] !== undefined) {
      return { status: "found", at: hits[0], replacement: [...replacement] };
    }
    if (hits.length > 1) return { status: "ambiguous", positions: hits };
  }

  const maxStart = Math.min(limitExclusive - 1, lines.length - expected.length);
  const indentHits: Array<{ at: number; shift: IndentShift }> = [];
  for (let start = 0; start <= maxStart; start += 1) {
    if (overlapsApplied(start, expected.length, applied)) continue;
    const shift = detectUniformIndent(lines.slice(start, start + expected.length), expected);
    if (shift) indentHits.push({ at: start, shift });
  }
  if (indentHits.length === 1 && indentHits[0]) {
    const { at, shift } = indentHits[0];
    return {
      status: "found",
      at,
      replacement: replacement.map((line) => applyIndentShift(line, shift)),
    };
  }
  if (indentHits.length > 1) {
    return { status: "ambiguous", positions: indentHits.map((hit) => hit.at) };
  }

  const unicodeHits = collectSequenceInRange(
    lines,
    expected,
    limitExclusive,
    applied,
    (a, b) => normalizeUnicodePunctuation(a.trimEnd()) === normalizeUnicodePunctuation(b.trimEnd()),
  );
  if (unicodeHits.length === 1 && unicodeHits[0] !== undefined) {
    return { status: "found", at: unicodeHits[0], replacement: [...replacement] };
  }
  if (unicodeHits.length > 1) return { status: "ambiguous", positions: unicodeHits };
  return { status: "none" };
}

export function applyHunks(label: string, previous: string, hunks: readonly Hunk[]): string {
  const ending = previous.includes("\r\n") ? "\r\n" : "\n";
  const normalized = previous.replaceAll("\r\n", "\n");
  const finalNewline = normalized.endsWith("\n");
  const lines = normalized.length === 0 ? [] : normalized.split("\n");
  if (finalNewline) lines.pop();
  const applied: AppliedSpan[] = [];
  let cursor = 0;

  for (const [index, hunk] of hunks.entries()) {
    let searchFrom = cursor;
    if (hunk.anchor !== undefined) {
      const anchorLine = findAnchorLine(lines, hunk.anchor, cursor);
      if (anchorLine < 0) {
        throw new Error(
          `Hunk ${index + 1} for ${label}: could not find @@ anchor "${hunk.anchor}" in the current file; read the file again and rebuild the patch`,
        );
      }
      if (hunk.lines.length === 0) {
        cursor = anchorLine + 1;
        continue;
      }
      searchFrom = anchorLine;
    }

    const expected = hunk.lines.filter((line) => line.kind !== "add").map((line) => line.text);
    const replacement = hunk.lines
      .filter((line) => line.kind !== "delete")
      .map((line) => line.text);

    if (expected.length === 0) {
      if (hunk.anchor !== undefined) {
        const insertAt = searchFrom + 1;
        lines.splice(insertAt, 0, ...replacement);
        recordAppliedSpan(applied, insertAt, 0, replacement.length);
        cursor = insertAt + replacement.length;
        continue;
      }
      throw new Error(`Hunk ${index + 1} for ${label} has only additions; add context lines`);
    }

    let match = locateHunk(lines, expected, replacement, searchFrom, hunk.eof === true);
    let outOfOrder = false;
    if (!match && hunk.anchor === undefined && hunk.eof !== true && searchFrom > 0) {
      const earlier = findOutOfOrderHunk(lines, expected, replacement, searchFrom, applied);
      if (earlier.status === "found") {
        match = { at: earlier.at, replacement: earlier.replacement };
        outOfOrder = true;
      } else if (earlier.status === "ambiguous") {
        const lineList = earlier.positions
          .slice(0, 5)
          .map((pos) => pos + 1)
          .join(", ");
        throw new Error(
          `Hunk ${index + 1} for ${label} matches multiple earlier locations (lines ${lineList}); add @@ anchor context or order hunks top-to-bottom`,
        );
      }
    }

    if (!match) {
      const firstTrimmed = expected.map((line) => line.trim()).find((line) => line.length >= 4);
      const near =
        firstTrimmed === undefined ? -1 : lines.findIndex((line) => line.trim() === firstTrimmed);
      const hint =
        near >= 0 && near < cursor
          ? ` (nearest trimmed match around line ${near + 1}, possibly overlapping an earlier hunk)`
          : near >= 0
            ? ` (nearest trimmed match around line ${near + 1})`
            : "";
      throw new Error(
        `Hunk ${index + 1} for ${label} does not match the current file${hint}; read the file again and rebuild the patch`,
      );
    }

    const delta = match.replacement.length - expected.length;
    lines.splice(match.at, expected.length, ...match.replacement);
    recordAppliedSpan(applied, match.at, expected.length, match.replacement.length);
    cursor = outOfOrder
      ? Math.max(cursor + delta, match.at + match.replacement.length)
      : match.at + match.replacement.length;
  }

  if (lines.length === 0) return "";
  const body = lines.join("\n") + (finalNewline ? "\n" : "");
  return ending === "\r\n" ? body.replaceAll("\n", "\r\n") : body;
}
