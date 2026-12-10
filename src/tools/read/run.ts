import type { Stats } from "node:fs";
import { createReadStream } from "node:fs";
import { stat } from "node:fs/promises";
import { imageMediaType } from "../../core/image";
import type { ToolResult } from "../../core/types";
import { truncateHead } from "../../util/truncate";
import type { ToolContext } from "../types";
import {
  type CodeSymbol,
  enclosingSymbolForLine,
  extractCodeSymbolsForFile,
} from "../util/code-symbols";
import { detectEncoding, type Encoding, SAMPLE_BYTES, sampleFile } from "../util/encoding";
import { formatHashline, hashLine } from "../util/hashline";
import { displayPath, resolveToolPath, windowsReservedPathError } from "../util/paths";
import { discoverScopedInstructionsForFile } from "../util/scoped-instructions";
import {
  formatJupyterNotebook,
  isNotebookPath,
  isPdfSample,
  missingPathSuggestions,
  readDirectory,
  readPdfFile,
} from "./formats";
import { runReadImage } from "./image";
import { readLineSlice } from "./line-slice";
import type { ReadArgs } from "./schema";

const MAX_FULL_READ_BYTES = 20 * 1024 * 1024;
const CHUNK_BYTES = 64 * 1024;
const MAX_BOUNDARY_SLACK_LINES = 15;
const MAX_DISPLAY_LINE_CHARS = 2_000;

function alignReadBounds(
  path: string,
  fullText: string | undefined,
  offset: number,
  limit: number,
): { offset: number; limit: number; symbols: CodeSymbol[] } {
  if (!fullText || fullText.length > 512_000) return { offset, limit, symbols: [] };
  const allLines = fullText
    .split("\n")
    .map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
  const symbols = extractCodeSymbolsForFile(path, allLines);
  if (symbols.length === 0) return { offset, limit, symbols };

  let nextOffset = offset;
  let endLine = offset + limit - 1;

  const startSym = enclosingSymbolForLine(symbols, nextOffset);
  if (
    startSym &&
    nextOffset > startSym.startLine &&
    nextOffset - startSym.startLine <= MAX_BOUNDARY_SLACK_LINES
  ) {
    const delta = nextOffset - startSym.startLine;
    nextOffset = startSym.startLine;
    endLine += delta;
  }

  const endSym = enclosingSymbolForLine(symbols, endLine);
  if (endSym && endLine < endSym.endLine && endSym.endLine - endLine <= MAX_BOUNDARY_SLACK_LINES) {
    endLine = endSym.endLine;
  }

  return {
    offset: nextOffset,
    limit: Math.max(limit, endLine - nextOffset + 1),
    symbols,
  };
}

function formatRemainingSymbols(symbols: readonly CodeSymbol[], shownEnd: number): string {
  const remaining = symbols.filter((sym) => sym.startLine > shownEnd);
  if (remaining.length === 0) return "";
  const listed = remaining
    .slice(0, 12)
    .map((sym) => `${sym.name} (L${sym.startLine}-${sym.endLine})`)
    .join(", ");
  const more = remaining.length > 12 ? `, +${remaining.length - 12} more` : "";
  return ` Remaining symbols in file: ${listed}${more}.`;
}

interface Streamed {
  lines: string[];
  lineLengths: number[];
  lineClipped: boolean[];
  total: number;
  complete: boolean;
  hasMore: boolean;
  clipped: boolean;
  fullText?: string;
}

function stripCarriageReturn(line: string): string {
  return line.endsWith("\r") ? line.slice(0, -1) : line;
}

// ponytail: a full read scans to EOF to keep exact totals; files above the
// threshold stop at the requested range, so they are not recorded for edit.
async function streamLines(
  path: string,
  start: number,
  encoding: Encoding,
  offset: number,
  limit: number,
  wantFull: boolean,
  maxOutputBytes: number,
  signal?: AbortSignal,
): Promise<Streamed> {
  const decoder = new TextDecoder(encoding);
  const lines: string[] = [];
  const lineLengths: number[] = [];
  const lineClipped: boolean[] = [];
  let fullText: string | undefined = wantFull ? "" : undefined;
  let partial = "";
  let lineFullLen = 0;
  let lineEndedWithCr = false;
  let lineWasClipped = false;
  let total = 0;
  let hasMore = false;
  let stopped = false;
  let clipped = false;
  let lineHasContent = false;
  let remaining = maxOutputBytes;

  const append = (text: string): void => {
    if (text.length > 0) {
      lineHasContent = true;
      lineEndedWithCr = text.endsWith("\r");
    }
    if (total + 1 < offset || total + 1 >= offset + limit) return;
    lineFullLen += text.length;
    const take = Math.min(text.length, Math.max(0, remaining - partial.length));
    partial += text.slice(0, take);
    if (take < text.length) {
      clipped = true;
      lineWasClipped = true;
    }
  };

  const push = (): void => {
    total += 1;
    if (total >= offset && total < offset + limit) {
      lines.push(stripCarriageReturn(partial));
      lineLengths.push(Math.max(0, lineFullLen - (lineEndedWithCr ? 1 : 0)));
      lineClipped.push(lineWasClipped);
      remaining -= partial.length;
    }
    if (total >= offset + limit) hasMore = true;
    partial = "";
    lineFullLen = 0;
    lineEndedWithCr = false;
    lineWasClipped = false;
    lineHasContent = false;
  };

  for await (const chunk of createReadStream(path, {
    start,
    highWaterMark: CHUNK_BYTES,
  })) {
    if (signal?.aborted) throw new Error("Read aborted");
    const text = decoder.decode(chunk, { stream: true });
    if (fullText !== undefined) fullText += text;
    let cursor = 0;
    let newline = text.indexOf("\n");
    while (newline >= 0) {
      append(text.slice(cursor, newline));
      push();
      cursor = newline + 1;
      newline = text.indexOf("\n", cursor);
    }
    append(text.slice(cursor));
    if (!wantFull && hasMore) {
      stopped = true;
      break;
    }
  }

  if (!stopped) {
    append(decoder.decode());
    if (lineHasContent) push();
  }

  return {
    lines,
    lineLengths,
    lineClipped,
    total,
    complete: !stopped,
    hasMore,
    clipped,
    ...(fullText === undefined ? {} : { fullText }),
  };
}

export async function runRead(
  args: ReadArgs,
  context: Pick<ToolContext, "inspectImage" | "saveMedia" | "signal" | "hashline"> & {
    cwd: string;
    limits: { readLimitLines: number; maxOutputBytes: number };
    reads: {
      record(path: string, content: string): void;
      markInstructionSeen?(path: string): boolean;
      wasRangeShown?(path: string, startLine: number, endLine: number, content: string): boolean;
      markRangeShown?(path: string, startLine: number, endLine: number, content: string): void;
    };
  },
): Promise<ToolResult> {
  if (context.signal?.aborted) return { ok: false, output: "", error: "Read aborted" };
  const reserved = windowsReservedPathError(args.path);
  if (reserved) return { ok: false, output: "", error: reserved };
  const path = resolveToolPath(context.cwd, args.path);
  const useHashline = context.hashline === true && !path.toLowerCase().endsWith(".py");
  let info: Stats;
  try {
    info = await stat(path);
  } catch {
    const suggestions = await missingPathSuggestions(context.cwd, path);
    const hint = suggestions.length > 0 ? ` Did you mean: ${suggestions.join(", ")}?` : "";
    return {
      ok: false,
      output: "",
      error: `File not found: ${args.path}.${hint}`.replace("..", "."),
    };
  }
  if (info.isDirectory()) {
    const dirOffset = args.offset !== undefined && args.offset > 0 ? args.offset : 1;
    const dirLimit =
      args.limit !== undefined && args.limit > 0 ? args.limit : context.limits.readLimitLines;
    return readDirectory(path, context.cwd, dirOffset, dirLimit, context.signal);
  }
  if (!info.isFile()) {
    return {
      ok: false,
      output: "",
      error: `${args.path} is not a regular file (FIFO or device); refusing to read it`,
    };
  }

  let sample: Uint8Array;
  try {
    sample = await sampleFile(path, info.size);
  } catch {
    return { ok: false, output: "", error: `Cannot read ${args.path}` };
  }
  if (imageMediaType(sample)) return runReadImage(path, args.focus, context);
  if (isPdfSample(sample)) {
    const pdfOffset = args.offset !== undefined && args.offset > 0 ? args.offset : 1;
    const pdfLimit =
      args.limit !== undefined && args.limit > 0 ? args.limit : context.limits.readLimitLines;
    return readPdfFile(path, context.cwd, args.pages, pdfOffset, pdfLimit, context.signal);
  }
  const detected = detectEncoding(sample);
  if (detected.binary) {
    return {
      ok: false,
      output: "",
      error: `${args.path} looks binary (non-text bytes in the first ${SAMPLE_BYTES} bytes); refusing to read it`,
    };
  }

  const notes: string[] = [];
  const tailLines =
    args.offset !== undefined && args.offset < 0 ? Math.abs(args.offset) : undefined;
  let offset = tailLines !== undefined ? 1 : (args.offset ?? 1);
  let limit =
    tailLines !== undefined
      ? Math.min(tailLines, args.limit ?? context.limits.readLimitLines)
      : args.limit;

  if (limit === undefined || limit < 1) {
    if (args.limit === 0) notes.push("Note: limit 0 was treated as the default.");
    limit = context.limits.readLimitLines;
  }
  if (offset < 1) {
    if (args.offset === 0) notes.push("Note: offset 0 was treated as 1.");
    offset = 1;
  }
  const headBudget =
    context.limits.maxOutputBytes > 512
      ? context.limits.maxOutputBytes - 256
      : context.limits.maxOutputBytes;
  if (args.characterOffset !== undefined)
    return readLineSlice(
      path,
      detected.encoding,
      detected.bomBytes,
      offset,
      args.characterOffset,
      headBudget,
      context.signal,
      context.reads,
    );

  if (isNotebookPath(path) && info.size <= MAX_FULL_READ_BYTES) {
    const rawText = await Bun.file(path).text();
    const formatted = formatJupyterNotebook(rawText);
    if (formatted !== undefined) {
      context.reads.record(path, rawText);
      const nbLines = formatted.split("\n");
      const start = Math.max(0, offset - 1);
      const slice = nbLines.slice(start, start + limit);
      const numbered = slice
        .map((line, i) =>
          useHashline ? formatHashline(start + i + 1, line) : `${start + i + 1}: ${line}`,
        )
        .join("\n");
      const trunc = truncateHead(numbered, limit, headBudget);
      const shownEnd = start + trunc.outputLines;
      const parts = [trunc.text];
      if (shownEnd < nbLines.length) {
        parts.push(
          `[Showing notebook lines ${start + 1}-${shownEnd} of ${nbLines.length}. Use offset=${shownEnd + 1} to continue.]`,
        );
      }
      return {
        ok: true,
        output: parts.join("\n\n"),
        data: {
          kind: "read",
          path: displayPath(context.cwd, path),
          notebook: true,
          totalLines: nbLines.length,
          start: start + 1,
          end: shownEnd,
        },
      };
    }
  }

  let streamed: Streamed;
  try {
    streamed = await streamLines(
      path,
      detected.bomBytes,
      detected.encoding,
      offset,
      limit,
      info.size <= MAX_FULL_READ_BYTES,
      context.limits.maxOutputBytes,
      context.signal,
    );
  } catch (error) {
    if (context.signal?.aborted) return { ok: false, output: "", error: "Read aborted" };
    throw error;
  }
  const total = streamed.total;

  if (total === 0) {
    if (streamed.fullText !== undefined) {
      context.reads.record(
        path,
        detected.bomBytes === 3 ? `\uFEFF${streamed.fullText}` : streamed.fullText,
      );
    }
    return {
      ok: true,
      output: "(empty file)",
      data: { kind: "read", path: displayPath(context.cwd, path), totalLines: 0, start: 0, end: 0 },
    };
  }
  if (tailLines !== undefined && streamed.fullText !== undefined) {
    offset = Math.max(1, total - tailLines + 1);
    const allLines = streamed.fullText
      .split("\n")
      .map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
    if (allLines.at(-1) === "" && allLines.length > total) allLines.pop();
    streamed.lines = allLines.slice(offset - 1, offset - 1 + limit);
  }
  if (offset > total) {
    return {
      ok: false,
      output: "",
      error: `Offset ${offset} is beyond the end of the file (${total} lines)`,
    };
  }

  const aligned =
    tailLines !== undefined
      ? { offset, limit, symbols: [] as CodeSymbol[] }
      : alignReadBounds(path, streamed.fullText, offset, limit);
  let selectedLines = streamed.lines.slice(0, limit);
  let fromFullText = tailLines !== undefined && streamed.fullText !== undefined;
  if (streamed.fullText !== undefined && (aligned.offset !== offset || aligned.limit !== limit)) {
    const allLines = streamed.fullText
      .split("\n")
      .map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
    if (allLines.at(-1) === "" && allLines.length > total) allLines.pop();
    offset = aligned.offset;
    limit = aligned.limit;
    selectedLines = allLines.slice(offset - 1, offset - 1 + limit);
    fromFullText = true;
  }

  let hadLongLine = false;
  const numbered = selectedLines
    .map((line, index) => {
      const lineNo = offset + index;
      const wasClipped = !fromFullText && streamed.lineClipped[index] === true;
      const fullLen = wasClipped
        ? Math.max(line.length, streamed.lineLengths[index] ?? line.length)
        : line.length;
      if (line.length > MAX_DISPLAY_LINE_CHARS || wasClipped) {
        hadLongLine = true;
        const preview =
          line.length > MAX_DISPLAY_LINE_CHARS ? line.slice(0, MAX_DISPLAY_LINE_CHARS) : line;
        const clipped = `${preview}... [line truncated, ${fullLen} chars; use offset=${lineNo} and characterOffset=${preview.length} to inspect]`;
        return useHashline && !wasClipped
          ? `${lineNo}:${hashLine(line)}|${clipped}`
          : `${lineNo}: ${clipped}`;
      }
      return useHashline ? formatHashline(lineNo, line) : `${lineNo}: ${line}`;
    })
    .join("\n");
  const truncation = truncateHead(numbered, limit, headBudget);
  if (truncation.outputLines === 0)
    return readLineSlice(
      path,
      detected.encoding,
      detected.bomBytes,
      offset,
      0,
      headBudget,
      context.signal,
      context.reads,
    );
  const shownEnd = offset + truncation.outputLines - 1;
  const remainingSymbolsHint =
    shownEnd < total ? formatRemainingSymbols(aligned.symbols, shownEnd) : "";
  const parts = [truncation.text];
  if (hadLongLine || streamed.clipped) {
    parts.push(
      "[Long lines truncated in place. Use characterOffset on a specific line or narrow with grep.]",
    );
  }

  if (truncation.truncated) {
    parts.push(
      `[Showing lines ${offset}-${shownEnd} of ${total}. Use offset=${shownEnd + 1} to continue.${remainingSymbolsHint}]`,
    );
  } else if (streamed.complete && shownEnd < total) {
    parts.push(
      `[${total - shownEnd} more lines. Use offset=${shownEnd + 1} to continue.${remainingSymbolsHint}]`,
    );
  } else if (streamed.hasMore) {
    parts.push(
      `[File continues after line ${shownEnd}. Use offset=${shownEnd + 1} to continue.${remainingSymbolsHint}]`,
    );
  }
  if (notes.length > 0) parts.push(notes.join(" "));

  if (streamed.fullText !== undefined) {
    const fullWithBom = detected.bomBytes === 3 ? `\uFEFF${streamed.fullText}` : streamed.fullText;
    context.reads.record(path, fullWithBom);
    if (context.reads.wasRangeShown?.(path, offset, shownEnd, fullWithBom)) {
      const rel = displayPath(context.cwd, path);
      return {
        ok: true,
        output: `File ${rel} lines ${offset}-${shownEnd} unchanged since earlier read in this session.`,
        data: {
          kind: "read",
          path: rel,
          totalLines: total,
          start: offset,
          end: shownEnd,
          unchanged: true,
        },
      };
    }
    context.reads.markRangeShown?.(path, offset, shownEnd, fullWithBom);
  }

  let scopedNotice: string | undefined;
  if (context.reads.markInstructionSeen) {
    const scoped = await discoverScopedInstructionsForFile(context.cwd, path, (p) =>
      context.reads.markInstructionSeen ? context.reads.markInstructionSeen(p) : false,
    );
    if (scoped.length > 0) {
      scopedNotice = scoped
        .map(
          (item) =>
            `<system-reminder>\nScoped instructions from ${item.path}:\n\n${item.text}\n</system-reminder>`,
        )
        .join("\n\n");
    }
  }

  return {
    ok: true,
    ...(scopedNotice ? { notice: scopedNotice } : {}),
    output: parts.join("\n\n"),
    data: {
      kind: "read",
      path: displayPath(context.cwd, path),
      totalLines: streamed.complete ? total : null,
      start: offset,
      end: shownEnd,
    },
  };
}
