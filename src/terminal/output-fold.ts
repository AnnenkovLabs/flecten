import { truncateMiddle } from "../util/truncate";

const PASSING_COLLAPSE_MIN = 4;
const BLANK_COLLAPSE_MIN = 3;
const LONG_OUTPUT_LINE_THRESHOLD = 80;
const ERROR_CONTEXT_LINES = 3;
const MARKER_RESERVE_BYTES = 180;

interface LineRange {
  start: number;
  end: number;
}

function hasPassingPrefix(trimmed: string): boolean {
  return (
    trimmed.startsWith("✓ ") ||
    trimmed.startsWith("✔ ") ||
    trimmed.startsWith("PASS ") ||
    trimmed.startsWith("[PASS]") ||
    trimmed.startsWith("(pass)") ||
    trimmed.startsWith("passed ") ||
    trimmed.endsWith(" ... ok") ||
    trimmed.startsWith("ok ") ||
    trimmed.startsWith("ok\t")
  );
}

/** Detects common passing test-runner lines without regexes. */
export function isPassingTestLine(trimmed: string): boolean {
  const s = trimmed.trim();
  if (s.length === 0 || !hasPassingPrefix(s)) return false;
  return !s.includes("FAIL") && !s.includes("ERROR");
}

/** Detects verbatim error or failure signal lines without regexes. */
export function isErrorSignalLine(trimmed: string): boolean {
  const s = trimmed.trim();
  if (s.length === 0) return false;
  if (
    s.startsWith("✓ ") ||
    s.startsWith("✔ ") ||
    s.startsWith("PASS ") ||
    s.startsWith("[PASS]") ||
    s.startsWith("(pass)")
  ) {
    return false;
  }
  return (
    s.startsWith("✖ ") ||
    s.startsWith("✗ ") ||
    s.startsWith("✘ ") ||
    s.startsWith("× ") ||
    s.startsWith("(fail) ") ||
    s.startsWith("FAIL") ||
    s.includes(" FAILED") ||
    s.endsWith("... FAILED") ||
    s.startsWith("ERROR") ||
    s.includes(" ERROR") ||
    s.includes("[ERROR]") ||
    s.includes("Error:") ||
    s.includes("Exception:") ||
    s.includes("AssertionError") ||
    s.includes("SyntaxError") ||
    s.includes("TypeError") ||
    s.includes("ReferenceError") ||
    s.startsWith("Traceback") ||
    s.startsWith("panic:") ||
    s.includes(" panic:") ||
    s.includes("error[") ||
    s.includes("error TS") ||
    s.startsWith("FATAL") ||
    s.includes(" FATAL") ||
    s.startsWith("fatal:")
  );
}

function collapseBlankRuns(lines: readonly string[]): string[] {
  const out: string[] = [];
  let blanks = 0;
  for (const line of lines) {
    if (line.trim().length === 0) {
      blanks += 1;
      if (blanks < BLANK_COLLAPSE_MIN) out.push(line);
      continue;
    }
    if (blanks >= BLANK_COLLAPSE_MIN) {
      // Replace 3+ consecutive blank lines with a single blank line.
      out.length = Math.max(0, out.length - (BLANK_COLLAPSE_MIN - 2));
    }
    blanks = 0;
    out.push(line);
  }
  if (blanks >= BLANK_COLLAPSE_MIN) {
    out.length = Math.max(0, out.length - (BLANK_COLLAPSE_MIN - 2));
  }
  return out;
}

/** Folds runs of passing tests on failure or long runs, and collapses excess blank runs. */
export function foldCommandOutput(text: string, exitCode?: number | null): string {
  if (text.length === 0) return text;
  const lines = collapseBlankRuns(text.split("\n"));
  const shouldFoldPassing =
    (exitCode !== undefined && exitCode !== 0) ||
    lines.length > LONG_OUTPUT_LINE_THRESHOLD ||
    lines.some((line) => isErrorSignalLine(line));
  if (!shouldFoldPassing) return lines.join("\n");

  const out: string[] = [];
  let passBuffer: string[] = [];
  const flush = (): void => {
    if (passBuffer.length === 0) return;
    if (passBuffer.length >= PASSING_COLLAPSE_MIN) {
      out.push(`... [${passBuffer.length} passing test lines omitted] ...`);
    } else {
      out.push(...passBuffer);
    }
    passBuffer = [];
  };

  for (const line of lines) {
    if (isPassingTestLine(line)) {
      passBuffer.push(line);
    } else {
      flush();
      out.push(line);
    }
  }
  flush();
  return out.join("\n");
}

function cutUtf8Head(text: string, maxBytes: number): string {
  const buffer = Buffer.from(text, "utf8");
  if (buffer.length <= maxBytes) return text;
  let end = Math.max(0, maxBytes);
  while (end > 0 && ((buffer[end] ?? 0) & 0xc0) === 0x80) end -= 1;
  return buffer.subarray(0, end).toString("utf8");
}

function mergeRanges(ranges: readonly LineRange[]): LineRange[] {
  if (ranges.length === 0) return [];
  const sorted = [...ranges].sort((a, b) => a.start - b.start);
  const merged: LineRange[] = [{ ...sorted[0]! }];
  for (let i = 1; i < sorted.length; i += 1) {
    const current = sorted[i]!;
    const last = merged[merged.length - 1]!;
    if (current.start <= last.end + 1) {
      last.end = Math.max(last.end, current.end);
    } else {
      merged.push({ ...current });
    }
  }
  return merged;
}

/**
 * Produces a bounded excerpt preserving head (~25%), verbatim error-signal windows
 * from the middle (~25%), and tail (~50%), strictly respecting maxBytes and maxLines.
 */
export function smartExcerptCommandOutput(
  text: string,
  maxBytes: number,
  maxLines: number,
): { text: string; truncated: boolean } {
  const lines = text.split("\n");
  if (lines.length <= maxLines && Buffer.byteLength(text, "utf8") <= maxBytes) {
    return { text, truncated: false };
  }
  if (maxBytes <= 0 || maxLines <= 0) return { text: "", truncated: true };
  if (maxBytes < 240) {
    const mid = maxBytes >= 100 ? truncateMiddle(text, maxBytes).text : cutUtf8Head(text, maxBytes);
    const bounded = Buffer.byteLength(mid, "utf8") <= maxBytes ? mid : cutUtf8Head(mid, maxBytes);
    return { text: bounded, truncated: true };
  }

  const lineBytes = lines.map((line) => Buffer.byteLength(line, "utf8"));
  const usableBytes = Math.max(64, maxBytes - MARKER_RESERVE_BYTES);
  const tailBudgetBytes = Math.floor(usableBytes * 0.5);
  const headBudgetBytes = Math.floor(usableBytes * 0.25);
  const tailBudgetLines = Math.max(1, Math.floor(maxLines * 0.5));
  const headBudgetLines = Math.max(1, Math.floor(maxLines * 0.25));

  let tailStart = lines.length;
  let tailBytes = 0;
  let tailCount = 0;
  while (tailStart > 0 && tailCount < tailBudgetLines) {
    const cost = lineBytes[tailStart - 1]! + (tailCount > 0 ? 1 : 0);
    if (tailBytes + cost > tailBudgetBytes) break;
    tailStart -= 1;
    tailBytes += cost;
    tailCount += 1;
  }

  let headEnd = 0;
  let headBytes = 0;
  let headCount = 0;
  while (headEnd < tailStart && headCount < headBudgetLines) {
    const cost = lineBytes[headEnd]! + (headCount > 0 ? 1 : 0);
    if (headBytes + cost > headBudgetBytes) break;
    headBytes += cost;
    headEnd += 1;
    headCount += 1;
  }

  if (headCount === 0 && tailCount === 0) {
    const mid = truncateMiddle(text, maxBytes).text;
    const bounded = Buffer.byteLength(mid, "utf8") <= maxBytes ? mid : cutUtf8Head(mid, maxBytes);
    return { text: bounded, truncated: true };
  }

  const rawWindows: LineRange[] = [];
  for (let i = headEnd; i < tailStart; i += 1) {
    if (isErrorSignalLine(lines[i]!)) {
      rawWindows.push({
        start: Math.max(headEnd, i - ERROR_CONTEXT_LINES),
        end: Math.min(tailStart - 1, i + ERROR_CONTEXT_LINES),
      });
    }
  }
  const mergedWindows = mergeRanges(rawWindows);
  const errBudgetBytes = Math.max(0, usableBytes - headBytes - tailBytes);
  const errBudgetLines = Math.max(0, maxLines - headCount - tailCount - 6);
  const keptWindows: LineRange[] = [];
  let errBytes = 0;
  let errLines = 0;

  for (const win of mergedWindows) {
    let end = win.start - 1;
    let addedBytes = 0;
    let addedLines = 0;
    for (let idx = win.start; idx <= win.end; idx += 1) {
      const cost = lineBytes[idx]! + 1;
      if (errBytes + addedBytes + cost > errBudgetBytes) break;
      if (errLines + addedLines + 1 > errBudgetLines) break;
      addedBytes += cost;
      addedLines += 1;
      end = idx;
    }
    if (end >= win.start) {
      keptWindows.push({ start: win.start, end });
      errBytes += addedBytes;
      errLines += addedLines;
    }
  }

  const ranges: LineRange[] = [];
  if (headEnd > 0) ranges.push({ start: 0, end: headEnd - 1 });
  ranges.push(...keptWindows);
  if (tailStart < lines.length) ranges.push({ start: tailStart, end: lines.length - 1 });

  const merged = mergeRanges(ranges);
  const out: string[] = [];
  if (merged.length > 0 && merged[0]!.start > 0) {
    out.push(`[... ${merged[0]!.start} lines omitted ...]`);
  }
  for (let i = 0; i < merged.length; i += 1) {
    const range = merged[i]!;
    if (i > 0) {
      const gap = range.start - merged[i - 1]!.end - 1;
      if (gap > 0) out.push(`[... ${gap} lines omitted ...]`);
    }
    for (let idx = range.start; idx <= range.end; idx += 1) {
      out.push(lines[idx]!);
    }
  }
  if (merged.length > 0 && merged[merged.length - 1]!.end < lines.length - 1) {
    out.push(`[... ${lines.length - 1 - merged[merged.length - 1]!.end} lines omitted ...]`);
  }

  let joined = out.join("\n");
  if (Buffer.byteLength(joined, "utf8") > maxBytes) {
    joined = truncateMiddle(joined, maxBytes).text;
    if (Buffer.byteLength(joined, "utf8") > maxBytes) joined = cutUtf8Head(joined, maxBytes);
  }
  return { text: joined, truncated: true };
}
