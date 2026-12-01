import { foldCommandOutput } from "./output-fold";
import type { CommandReportInput } from "./types";

const TRUNCATION_MARKER = "[... output truncated ...]";
const BINARY_SAMPLE_CHARS = 4096;
const DUPLICATE_LINE_THRESHOLD = 4;

function isBinaryStreamText(text: string): boolean {
  const sampleLen = Math.min(text.length, BINARY_SAMPLE_CHARS);
  if (sampleLen === 0) return false;
  let bad = 0;
  for (let i = 0; i < sampleLen; i++) {
    const code = text.charCodeAt(i);
    if (code === 0) return true;
    if (
      code === 0xfffd ||
      (code < 32 && code !== 9 && code !== 10 && code !== 13 && code !== 27 && code !== 8)
    ) {
      bad += 1;
    }
  }
  return bad / sampleLen > 0.15;
}

function collapseRepeatedLines(lines: readonly string[]): string[] {
  const out: string[] = [];
  let index = 0;
  while (index < lines.length) {
    const line = lines[index] ?? "";
    let end = index + 1;
    if (line.trim().length > 0) {
      while (end < lines.length && lines[end] === line) end += 1;
    }
    const count = end - index;
    out.push(line);
    if (count >= DUPLICATE_LINE_THRESHOLD) {
      out.push(`... [repeated ${count - 1} more times] ...`);
    } else {
      for (let i = 1; i < count; i++) out.push(line);
    }
    index = end;
  }
  return out;
}

function resolveCarriageReturnLine(rawLine: string): string {
  if (!rawLine.includes("\r")) return rawLine;
  const segments = rawLine.split("\r");
  let current = "";
  for (const segment of segments) {
    if (segment.length === 0) continue;
    if (segment.length >= current.length) {
      current = segment;
    } else {
      current = `${segment}${current.slice(segment.length)}`;
    }
  }
  return current;
}

export function cleanTerminalStreamText(text: string, exitCode: number | null): string {
  if (isBinaryStreamText(text)) {
    return `[binary output: ${Buffer.byteLength(text, "utf8")} bytes omitted]`;
  }
  const stripped = Bun.stripANSI(text).replaceAll("\r\n", "\n");
  const resolvedLines = stripped.split("\n").map(resolveCarriageReturnLine);
  while (resolvedLines.length > 0 && (resolvedLines.at(-1) ?? "").trim().length === 0) {
    resolvedLines.pop();
  }
  if (resolvedLines.length === 0) return "";
  const folded = foldCommandOutput(resolvedLines.join("\n"), exitCode);
  const filtered = collapseRepeatedLines(folded.split("\n"));
  return filtered.join("\n").trimEnd();
}

export function formatCommandReport(input: CommandReportInput): string {
  const stdout = cleanTerminalStreamText(input.stdout, input.exitCode);
  const stderr = cleanTerminalStreamText(input.stderr, input.exitCode);
  const parts: string[] = [];
  if (stdout.length > 0) parts.push(stdout);
  if (stderr.length > 0) parts.push(parts.length > 0 ? `stderr:\n${stderr}` : stderr);
  const meta: string[] = [];
  if (input.exitCode !== null && input.exitCode !== 0) meta.push(`exit code ${input.exitCode}`);
  if (input.signal) meta.push(`signal ${input.signal}`);
  if (input.timedOut) meta.push("timed out");
  if (meta.length > 0) parts.push(`[${meta.join(", ")}]`);
  if (input.truncated) parts.push(TRUNCATION_MARKER);
  return parts.length > 0 ? `${parts.join("\n\n")}\n` : "(no output)\n";
}
