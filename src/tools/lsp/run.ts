import { stat } from "node:fs/promises";
import { fileURLToPath, pathToFileURL } from "node:url";
import type { ToolResult } from "../../core/types";
import { isObject } from "../../util/json";
import type { ToolContext } from "../types";
import { displayPath, resolveToolPath } from "../util/paths";
import type { LspArgs } from "./schema";

const MAX_LOCATIONS = 50;
const MAX_SYMBOLS = 80;

export interface LspLocationView {
  path: string;
  line: number;
  column: number;
}

export interface LspSymbolView {
  name: string;
  detail?: string;
  path?: string;
  line: number;
  column: number;
  depth: number;
}

function isIdentChar(code: number): boolean {
  return (
    (code >= 48 && code <= 57) ||
    (code >= 65 && code <= 90) ||
    (code >= 97 && code <= 122) ||
    code === 95 ||
    code === 36
  );
}

function parseSymbolQuery(raw: string): { name: string; occurrence: number; explicit: boolean } {
  const hash = raw.lastIndexOf("#");
  if (hash > 0 && hash < raw.length - 1) {
    const suffix = raw.slice(hash + 1);
    let allDigits = true;
    for (let i = 0; i < suffix.length; i += 1) {
      const code = suffix.charCodeAt(i);
      if (code < 48 || code > 57) {
        allDigits = false;
        break;
      }
    }
    if (allDigits) {
      const parsed = Number.parseInt(suffix, 10);
      if (parsed > 0) return { name: raw.slice(0, hash), occurrence: parsed, explicit: true };
    }
  }
  return { name: raw, occurrence: 1, explicit: false };
}

function findWordOccurrences(line: string, symbol: string): number[] {
  const hits: number[] = [];
  let from = 0;
  while (from <= line.length - symbol.length) {
    const at = line.indexOf(symbol, from);
    if (at < 0) break;
    const before = at > 0 ? line.charCodeAt(at - 1) : 0;
    const after = at + symbol.length < line.length ? line.charCodeAt(at + symbol.length) : 0;
    const wordStart = !isIdentChar(symbol.charCodeAt(0)) || !isIdentChar(before);
    const wordEnd = !isIdentChar(symbol.charCodeAt(symbol.length - 1)) || !isIdentChar(after);
    if (wordStart && wordEnd) hits.push(at + 1);
    from = at + 1;
  }
  if (hits.length > 0) return hits;
  let looseFrom = 0;
  while (looseFrom <= line.length - symbol.length) {
    const at = line.indexOf(symbol, looseFrom);
    if (at < 0) break;
    hits.push(at + 1);
    looseFrom = at + 1;
  }
  return hits;
}

function firstIdentifierColumn(line: string): number {
  for (let i = 0; i < line.length; i += 1) {
    if (isIdentChar(line.charCodeAt(i))) return i + 1;
  }
  return 1;
}

export function resolveLspPosition(
  content: string,
  line: number | undefined,
  column: number | undefined,
  symbol: string | undefined,
): { line: number; column: number } | { error: string } {
  const lines = content
    .split("\n")
    .map((entry) => (entry.endsWith("\r") ? entry.slice(0, -1) : entry));
  if (symbol) {
    const { name, occurrence, explicit } = parseSymbolQuery(symbol);
    if (line !== undefined) {
      const target = lines[line - 1];
      if (target === undefined)
        return { error: `Line ${line} is out of range (${lines.length} lines).` };
      const cols = findWordOccurrences(target, name);
      const col = cols[occurrence - 1];
      if (col === undefined) {
        return {
          error: `Symbol "${name}" (occurrence #${occurrence}) not found on line ${line}.`,
        };
      }
      return { line, column: col };
    }
    const matches: Array<{ line: number; column: number }> = [];
    for (let i = 0; i < lines.length; i += 1) {
      for (const col of findWordOccurrences(lines[i] ?? "", name)) {
        matches.push({ line: i + 1, column: col });
      }
    }
    if (matches.length === 0) return { error: `Symbol "${name}" not found in file.` };
    if (explicit) {
      const picked = matches[occurrence - 1];
      if (picked) return picked;
      return {
        error: `Symbol "${name}" (occurrence #${occurrence}) out of range (${matches.length} matches).`,
      };
    }
    if (matches.length === 1 && matches[0]) return matches[0];
    const sample = matches
      .slice(0, 6)
      .map((m) => `L${m.line}:${m.column}`)
      .join(", ");
    return {
      error: `Symbol "${name}" appears ${matches.length} times (${sample}${matches.length > 6 ? ", ..." : ""}). Pass line to disambiguate.`,
    };
  }
  if (line === undefined) return { error: "Provide line (or symbol) for this LSP operation." };
  const target = lines[line - 1];
  if (target === undefined)
    return { error: `Line ${line} is out of range (${lines.length} lines).` };
  return { line, column: column ?? firstIdentifierColumn(target) };
}

function formatUri(cwd: string, uri: string): string {
  try {
    return displayPath(cwd, fileURLToPath(uri));
  } catch {
    return uri;
  }
}

function parseRangePos(range: unknown): { line: number; column: number } {
  if (!isObject(range) || !isObject(range.start)) return { line: 1, column: 1 };
  const line = typeof range.start.line === "number" ? range.start.line + 1 : 1;
  const column = typeof range.start.character === "number" ? range.start.character + 1 : 1;
  return { line, column };
}

function extractLocations(cwd: string, raw: unknown): LspLocationView[] {
  const list = Array.isArray(raw) ? raw : isObject(raw) ? [raw] : [];
  const locations: LspLocationView[] = [];
  for (const item of list.slice(0, MAX_LOCATIONS)) {
    if (!isObject(item)) continue;
    const uri =
      typeof item.uri === "string"
        ? item.uri
        : typeof item.targetUri === "string"
          ? item.targetUri
          : undefined;
    const range = item.range ?? item.targetSelectionRange ?? item.targetRange;
    if (!uri) continue;
    const pos = parseRangePos(range);
    locations.push({ path: formatUri(cwd, uri), line: pos.line, column: pos.column });
  }
  return locations;
}

function formatLocations(locations: readonly LspLocationView[], totalRaw: number): string {
  if (locations.length === 0) return "No locations found.";
  const lines = locations.map((loc) => `- ${loc.path}:${loc.line}:${loc.column}`);
  if (totalRaw > MAX_LOCATIONS) lines.push(`... and ${totalRaw - MAX_LOCATIONS} more`);
  return lines.join("\n");
}

function formatHover(raw: unknown): string {
  if (!isObject(raw) || raw.contents === undefined) return "No hover information available.";
  const contents = raw.contents;
  if (typeof contents === "string") return contents.trim() || "No hover information available.";
  if (isObject(contents) && typeof contents.value === "string") {
    return contents.value.trim() || "No hover information available.";
  }
  if (Array.isArray(contents)) {
    const parts = contents
      .map((entry) => {
        if (typeof entry === "string") return entry.trim();
        if (isObject(entry) && typeof entry.value === "string") return entry.value.trim();
        return "";
      })
      .filter((entry) => entry.length > 0);
    return parts.join("\n\n") || "No hover information available.";
  }
  return "No hover information available.";
}

function extractSymbols(cwd: string, raw: unknown): LspSymbolView[] {
  if (!Array.isArray(raw) || raw.length === 0) return [];
  const out: LspSymbolView[] = [];
  const walk = (entries: readonly unknown[], depth: number): void => {
    for (const item of entries) {
      if (out.length >= MAX_SYMBOLS) return;
      if (!isObject(item) || typeof item.name !== "string") continue;
      if (isObject(item.location) && typeof item.location.uri === "string") {
        const pos = parseRangePos(item.location.range);
        out.push({
          name: item.name,
          path: formatUri(cwd, item.location.uri),
          line: pos.line,
          column: pos.column,
          depth,
        });
      } else {
        const pos = parseRangePos(item.selectionRange ?? item.range);
        const detail = typeof item.detail === "string" && item.detail ? item.detail : undefined;
        out.push({
          name: item.name,
          ...(detail ? { detail } : {}),
          line: pos.line,
          column: pos.column,
          depth,
        });
      }
      if (Array.isArray(item.children) && item.children.length > 0) {
        walk(item.children, depth + 1);
      }
    }
  };
  walk(raw, 0);
  return out;
}

function formatSymbols(symbols: readonly LspSymbolView[]): string {
  if (symbols.length === 0) return "No symbols found.";
  return symbols
    .map((sym) => {
      const indent = "  ".repeat(sym.depth);
      if (sym.path) return `${indent}- ${sym.name} (${sym.path}:${sym.line}:${sym.column})`;
      const detail = sym.detail ? ` : ${sym.detail}` : "";
      return `${indent}- ${sym.name}${detail} (line ${sym.line}:${sym.column})`;
    })
    .join("\n");
}

const POSITION_OPS = new Set(["definition", "implementation", "references", "hover"]);

export async function runLsp(args: LspArgs, context: ToolContext): Promise<ToolResult> {
  if (context.signal.aborted) return { ok: false, output: "", error: "LSP query aborted" };
  const file = resolveToolPath(context.cwd, args.path);
  try {
    const info = await stat(file);
    if (!info.isFile())
      return { ok: false, output: "", error: `${args.path} is not a regular file` };
  } catch {
    return { ok: false, output: "", error: `File not found: ${args.path}` };
  }
  if (!context.diagnostics) {
    return { ok: false, output: "", error: "Language server diagnostics service is unavailable." };
  }
  const relPath = displayPath(context.cwd, file);
  if (args.op === "diagnostics") {
    if (!context.diagnostics.inspectFile) {
      return { ok: false, output: "", error: "File diagnostics inspection is unavailable." };
    }
    const items = await context.diagnostics.inspectFile(
      file,
      { includeWarnings: args.includeWarnings !== false },
      context.signal,
    );
    if (!items || items.length === 0) {
      return {
        ok: true,
        output: `No diagnostics in ${relPath}.`,
        data: { kind: "lsp", op: args.op, path: relPath, count: 0, diagnostics: [] },
      };
    }
    const normalized = items.map((item) => ({
      path: displayPath(context.cwd, item.file),
      line: item.line,
      column: item.column,
      severity: item.severity ?? "error",
      ...(item.code ? { code: item.code } : {}),
      ...(item.source ? { source: item.source } : {}),
      message: item.message,
    }));
    const lines = normalized.map((item) => {
      const tag = item.code ? ` [${item.code}]` : item.source ? ` [${item.source}]` : "";
      return `- [${item.severity}] line ${item.line}:${item.column}${tag}: ${item.message}`;
    });
    return {
      ok: true,
      output: lines.join("\n"),
      data: {
        kind: "lsp",
        op: args.op,
        path: relPath,
        count: normalized.length,
        diagnostics: normalized,
      },
    };
  }

  if (!context.diagnostics.queryLsp) {
    return { ok: false, output: "", error: "Interactive LSP queries are unavailable." };
  }

  const uri = pathToFileURL(file).href;
  let line1 = args.line ?? 1;
  let col1 = args.column ?? 1;
  if (POSITION_OPS.has(args.op)) {
    const content = await Bun.file(file).text();
    const resolved = resolveLspPosition(content, args.line, args.column, args.symbol);
    if ("error" in resolved) return { ok: false, output: "", error: resolved.error };
    line1 = resolved.line;
    col1 = resolved.column;
  }

  const positionParams = {
    textDocument: { uri },
    position: { line: Math.max(0, line1 - 1), character: Math.max(0, col1 - 1) },
  };
  let method: string;
  let params: Record<string, unknown>;
  if (args.op === "definition") {
    method = "textDocument/definition";
    params = positionParams;
  } else if (args.op === "implementation") {
    method = "textDocument/implementation";
    params = positionParams;
  } else if (args.op === "references") {
    method = "textDocument/references";
    params = { ...positionParams, context: { includeDeclaration: true } };
  } else if (args.op === "hover") {
    method = "textDocument/hover";
    params = positionParams;
  } else if (args.op === "documentSymbol") {
    method = "textDocument/documentSymbol";
    params = { textDocument: { uri } };
  } else {
    method = "workspace/symbol";
    params = { query: args.query ?? "" };
  }

  const raw = await context.diagnostics.queryLsp(file, method, params, context.signal);
  if (raw === undefined) {
    return {
      ok: false,
      output: "",
      error: `No active language server available for ${relPath}. Install the language server for this file type or fall back to grep.`,
    };
  }

  if (args.op === "hover") {
    const hover = formatHover(raw);
    return {
      ok: true,
      output: hover,
      data: { kind: "lsp", op: args.op, path: relPath, line: line1, column: col1, hover },
    };
  }
  if (args.op === "documentSymbol" || args.op === "workspaceSymbol") {
    const symbols = extractSymbols(context.cwd, raw);
    return {
      ok: true,
      output: formatSymbols(symbols),
      data: { kind: "lsp", op: args.op, path: relPath, count: symbols.length, symbols },
    };
  }
  const totalRaw = Array.isArray(raw) ? raw.length : isObject(raw) ? 1 : 0;
  const locations = extractLocations(context.cwd, raw);
  return {
    ok: true,
    output: formatLocations(locations, totalRaw),
    data: {
      kind: "lsp",
      op: args.op,
      path: relPath,
      line: line1,
      column: col1,
      count: locations.length,
      locations,
    },
  };
}
