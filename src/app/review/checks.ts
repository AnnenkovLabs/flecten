import type { ReviewSeverity } from "../../../shared/review";
import type { ReviewFinding } from "../../../shared/review-run";
import { squash } from "./text";

const CONFIDENCE_ANCHORS = [0, 25, 50, 75, 100] as const;
const MAX_RANGE = 40;
const NEAR = 30;
const QUOTE_LINES = 3;
const MIN_QUOTE = 6;
const MAX_EVIDENCE = 600;

/** One finding as a reviewer reported it, before the harness has checked anything. */
export interface Candidate {
  title: string;
  severity: ReviewSeverity;
  confidence: number;
  file: string;
  startLine: number;
  endLine?: number | undefined;
  evidence: string;
  body: string;
  suggestion?: string | undefined;
  preExisting?: boolean | undefined;
  lens: string;
  reviewer: string;
  model: string;
}

export interface CheckedFile {
  /** Lines of the current file. Undefined when the file does not exist or cannot be read. */
  lines: readonly string[] | undefined;
  /** Changed line ranges of a change target. Undefined for an area, where every line counts. */
  changed: ReadonlyArray<readonly [number, number]> | undefined;
}

export type DropReason = "empty" | "no-file" | "no-confidence";

export interface CheckResult {
  finding?: ReviewFinding;
  dropped?: DropReason;
}

/** Snaps a reported confidence to the nearest anchor; a 0..1 scale is read as a fraction. */
export function snapConfidence(value: number): number {
  const scaled = value > 0 && value <= 1 ? value * 100 : value;
  let best = 0;
  for (const anchor of CONFIDENCE_ANCHORS) {
    if (Math.abs(anchor - scaled) < Math.abs(best - scaled)) best = anchor;
  }
  return best;
}

export function normalizePath(path: string): string {
  let clean = path.trim().split("\\").join("/");
  while (clean.startsWith("./")) clean = clean.slice(2);
  return clean;
}

function clampLine(value: number, total: number): number {
  const line = Number.isFinite(value) ? Math.trunc(value) : 1;
  return Math.min(total, Math.max(1, line));
}

/** Up to three non-empty quoted lines, squashed. Too short a quote proves nothing. */
export function quoteLines(evidence: string): string[] {
  const lines: string[] = [];
  for (const raw of evidence.split("\n")) {
    const line = squash(raw);
    if (line.length > 0) lines.push(line);
    if (lines.length === QUOTE_LINES) break;
  }
  return lines.join("").length < MIN_QUOTE ? [] : lines;
}

function evidenceText(evidence: string): string {
  const lines: string[] = [];
  for (const raw of evidence.split("\n")) {
    const line = raw.trimEnd();
    if (line.trim().length > 0) lines.push(line);
    if (lines.length === QUOTE_LINES) break;
  }
  return lines.join("\n").slice(0, MAX_EVIDENCE);
}

/** 0-based line where the quote starts, searching near the cited line first, or -1. */
export function anchorQuote(
  flat: readonly string[],
  quote: readonly string[],
  near: number,
): number {
  if (quote.length === 0) return -1;
  const matches = (at: number): boolean => {
    for (let offset = 0; offset < quote.length; offset += 1) {
      const line = flat[at + offset];
      if (line === undefined || !line.includes(quote[offset] ?? "")) return false;
    }
    return true;
  };
  for (let distance = 0; distance <= NEAR; distance += 1) {
    if (near - distance >= 0 && matches(near - distance)) return near - distance;
    if (distance > 0 && matches(near + distance)) return near + distance;
  }
  for (let at = 0; at < flat.length; at += 1) {
    if (matches(at)) return at;
  }
  return -1;
}

function overlaps(
  ranges: ReadonlyArray<readonly [number, number]>,
  start: number,
  end: number,
): boolean {
  for (const [from, to] of ranges) {
    if (start <= to + 1 && end >= from - 1) return true;
  }
  return false;
}

/**
 * Deterministic checks of one candidate: the file exists, the range is inside it, the quote
 * is re-anchored, overlap with changed lines is computed. A quote that cannot be found caps
 * confidence at 50. Nothing here asks a model.
 */
export function checkCandidate(id: string, raw: Candidate, file: CheckedFile): CheckResult {
  const title = raw.title.trim();
  const body = raw.body.trim();
  if (title.length === 0 || body.length === 0) return { dropped: "empty" };
  if (file.lines === undefined) return { dropped: "no-file" };
  let confidence = snapConfidence(raw.confidence);
  if (confidence === 0) return { dropped: "no-confidence" };
  const total = Math.max(1, file.lines.length);
  let start = clampLine(raw.startLine, total);
  let end = Math.max(start, clampLine(raw.endLine ?? raw.startLine, total));
  if (end - start > MAX_RANGE) end = start + MAX_RANGE;
  const quote = quoteLines(raw.evidence);
  const at = anchorQuote(file.lines.map(squash), quote, start - 1);
  const anchored = at >= 0;
  if (anchored) {
    const first = at + 1;
    const last = first + quote.length - 1;
    if (first < start || last > end) {
      const span = end - start;
      start = first;
      end = Math.min(total, Math.max(last, first + span));
    }
  } else if (confidence > 50) {
    confidence = 50;
  }
  const changed = file.changed;
  const inChange = changed === undefined || changed.length === 0 || overlaps(changed, start, end);
  const suggestion = raw.suggestion?.trim();
  return {
    finding: {
      id,
      title,
      severity: raw.severity,
      confidence,
      file: normalizePath(raw.file),
      startLine: start,
      endLine: end,
      evidence: evidenceText(raw.evidence),
      body,
      ...(suggestion ? { suggestion } : {}),
      preExisting: raw.preExisting === true || !inChange,
      lens: raw.lens,
      sources: [{ reviewer: raw.reviewer, model: raw.model }],
      anchored,
      inChange,
      verification: "unverified",
      triage: "open",
    },
  };
}
