import type { Dirent } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { extractJsTsSymbols, isJsTsFile } from "../util/ast-symbols";
import { extractCodeSymbols } from "../util/code-symbols";
import type { FileDiagnostics } from "./types";

const MAX_CHANGED_SYMBOLS = 5;
const MAX_CALLERS = 10;
const RG_TIMEOUT_MS = 1500;

export interface ChangedExportedSignature {
  readonly name: string;
  readonly line: number;
  readonly beforeSig: string;
  readonly afterSig: string;
}

export interface RippleChecklistInput {
  readonly cwd: string;
  readonly filePath: string;
  readonly before: string;
  readonly after: string;
  readonly diagnostics?: FileDiagnostics;
  readonly signal?: AbortSignal;
  /** Files the model already read in this session are not listed as unvisited callers. */
  readonly visited?: (absPath: string) => boolean;
}

const REMOVED = "(removed)";

interface CallerHit {
  readonly file: string;
  readonly line: number;
  readonly symbol: string;
  readonly snippet: string;
}

function normalizeHeader(line: string): string {
  const brace = line.indexOf("{");
  const slice = brace >= 0 ? line.slice(0, brace) : line;
  let out = "";
  let gap = false;
  for (let i = 0; i < slice.length; i += 1) {
    const ch = slice[i] ?? "";
    if (ch.trim().length === 0) {
      if (out.length > 0) gap = true;
      continue;
    }
    if (gap) {
      out += " ";
      gap = false;
    }
    out += ch;
  }
  return out;
}

function isIdentChar(code: number): boolean {
  return (
    (code >= 65 && code <= 90) ||
    (code >= 97 && code <= 122) ||
    (code >= 48 && code <= 57) ||
    code === 95 ||
    code === 36
  );
}

function containsWholeIdentifier(line: string, name: string): boolean {
  if (name.length === 0) return false;
  let pos = line.indexOf(name);
  while (pos >= 0) {
    const beforeOk = pos === 0 || !isIdentChar(line.charCodeAt(pos - 1));
    const end = pos + name.length;
    const afterOk = end >= line.length || !isIdentChar(line.charCodeAt(end));
    if (beforeOk && afterOk) return true;
    pos = line.indexOf(name, pos + 1);
  }
  return false;
}

export function detectChangedExportedSignatures(
  filePath: string,
  before: string,
  after: string,
): Array<{ name: string; line: number; beforeSig: string; afterSig: string }> {
  if (before === after) return [];
  const changes: Array<{ name: string; line: number; beforeSig: string; afterSig: string }> = [];

  if (isJsTsFile(filePath)) {
    const beforeSyms = extractJsTsSymbols(before, filePath).filter((s) => s.exported);
    const afterSyms = extractJsTsSymbols(after, filePath).filter((s) => s.exported);

    const beforeMap = new Map<string, { line: number; signature: string }>();
    for (const sym of beforeSyms) {
      if (!beforeMap.has(sym.name)) {
        beforeMap.set(sym.name, { line: sym.startLine, signature: sym.signature });
      }
    }
    for (const sym of afterSyms) {
      const prev = beforeMap.get(sym.name);
      if (!prev) continue;
      if (prev.signature !== sym.signature) {
        changes.push({
          name: sym.name,
          line: sym.startLine,
          beforeSig: prev.signature,
          afterSig: sym.signature,
        });
      }
    }
    const kept = new Set(afterSyms.map((sym) => sym.name));
    for (const [name, prev] of beforeMap) {
      if (!kept.has(name)) {
        changes.push({ name, line: prev.line, beforeSig: prev.signature, afterSig: REMOVED });
      }
    }
    return changes;
  }

  const beforeLines = before.split("\n");
  const afterLines = after.split("\n");
  const beforeMap = new Map<string, { line: number; signature: string }>();
  for (const sym of extractCodeSymbols(beforeLines)) {
    const header = normalizeHeader(beforeLines[sym.startLine - 1] ?? "");
    if (!beforeMap.has(sym.name)) {
      beforeMap.set(sym.name, { line: sym.startLine, signature: header });
    }
  }
  for (const sym of extractCodeSymbols(afterLines)) {
    const prev = beforeMap.get(sym.name);
    if (!prev) continue;
    const header = normalizeHeader(afterLines[sym.startLine - 1] ?? "");
    if (prev.signature !== header) {
      changes.push({
        name: sym.name,
        line: sym.startLine,
        beforeSig: prev.signature,
        afterSig: header,
      });
    }
  }
  return changes;
}

function findSymbolColumn(source: string, line1Based: number, name: string): number {
  const lines = source.split("\n");
  const line = lines[line1Based - 1] ?? "";
  const idx = line.indexOf(name);
  return idx >= 0 ? idx : 0;
}

async function queryLspCallers(
  absFile: string,
  after: string,
  change: ChangedExportedSignature,
  diagnostics: FileDiagnostics,
  signal?: AbortSignal,
): Promise<CallerHit[]> {
  if (!diagnostics.queryLsp) return [];
  try {
    const raw = await diagnostics.queryLsp(
      absFile,
      "textDocument/references",
      {
        textDocument: { uri: pathToFileURL(absFile).href },
        position: {
          line: Math.max(0, change.line - 1),
          character: findSymbolColumn(after, change.line, change.name),
        },
        context: { includeDeclaration: false },
      },
      signal,
    );
    if (!Array.isArray(raw)) return [];
    const hits: CallerHit[] = [];
    for (const item of raw) {
      if (!item || typeof item !== "object") continue;
      const loc = item as { uri?: unknown; range?: { start?: { line?: unknown } } };
      if (typeof loc.uri !== "string" || !loc.uri.startsWith("file://")) continue;
      let targetFile: string;
      try {
        targetFile = resolve(fileURLToPath(loc.uri));
      } catch {
        continue;
      }
      if (targetFile === absFile) continue;
      const lineNum =
        typeof loc.range?.start?.line === "number" ? Math.max(1, loc.range.start.line + 1) : 1;
      hits.push({ file: targetFile, line: lineNum, symbol: change.name, snippet: "" });
      if (hits.length >= MAX_CALLERS) break;
    }
    return hits;
  } catch {
    return [];
  }
}

const FALLBACK_SKIP = new Set([".git", "node_modules", "dist", "build", ".flecten", ".agents"]);

async function queryFsCallers(
  cwd: string,
  absFile: string,
  symbolName: string,
  signal?: AbortSignal,
): Promise<CallerHit[]> {
  const hits: CallerHit[] = [];
  const queue: string[] = [cwd];
  let visited = 0;
  while (queue.length > 0 && hits.length < MAX_CALLERS && visited < 500 && !signal?.aborted) {
    const dir = queue.shift();
    if (!dir) break;
    let entries: Dirent[];
    try {
      entries = await readdir(dir, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (hits.length >= MAX_CALLERS || signal?.aborted) break;
      const full = join(dir, entry.name);
      if (entry.isDirectory()) {
        if (!FALLBACK_SKIP.has(entry.name)) queue.push(full);
        continue;
      }
      if (!entry.isFile()) continue;
      const resolved = resolve(full);
      if (resolved === absFile) continue;
      visited += 1;
      let text: string;
      try {
        text = await readFile(resolved, "utf8");
      } catch {
        continue;
      }
      if (text.length > 256 * 1024 || text.includes("\0") || !text.includes(symbolName)) continue;
      const lines = text.split("\n");
      for (let i = 0; i < lines.length && hits.length < MAX_CALLERS; i += 1) {
        const snippet = (lines[i] ?? "").trim();
        if (!containsWholeIdentifier(snippet, symbolName)) continue;
        hits.push({
          file: resolved,
          line: i + 1,
          symbol: symbolName,
          snippet: snippet.length > 100 ? `${snippet.slice(0, 100)}...` : snippet,
        });
      }
    }
  }
  return hits;
}

async function queryRgCallers(
  cwd: string,
  absFile: string,
  symbolName: string,
  signal?: AbortSignal,
): Promise<CallerHit[]> {
  const rg = Bun.which("rg");
  if (!rg) return queryFsCallers(cwd, absFile, symbolName, signal);
  if (signal?.aborted) return [];

  let proc: ReturnType<typeof Bun.spawn> | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const onAbort = (): void => {
    try {
      proc?.kill();
    } catch {}
  };

  try {
    proc = Bun.spawn({
      cmd: [
        rg,
        "--fixed-strings",
        "--line-number",
        "--no-heading",
        "--max-count",
        "20",
        "--glob",
        "!.git",
        "--glob",
        "!node_modules",
        "--glob",
        "!dist",
        "--glob",
        "!build",
        "--",
        symbolName,
        ".",
      ],
      cwd,
      stdout: "pipe",
      stderr: "ignore",
    });
    signal?.addEventListener("abort", onAbort, { once: true });
    timer = setTimeout(() => {
      try {
        proc?.kill();
      } catch {}
    }, RG_TIMEOUT_MS);

    const stdout = proc.stdout;
    const output = stdout && typeof stdout !== "number" ? await new Response(stdout).text() : "";
    await proc.exited;

    const hits: CallerHit[] = [];
    for (const rawLine of output.split("\n")) {
      if (rawLine.length === 0) continue;
      const firstColon = rawLine.indexOf(":");
      if (firstColon <= 0) continue;
      const secondColon = rawLine.indexOf(":", firstColon + 1);
      if (secondColon <= firstColon + 1) continue;
      const matchedPath = resolve(cwd, rawLine.slice(0, firstColon));
      if (matchedPath === absFile) continue;
      const lineNum = Number.parseInt(rawLine.slice(firstColon + 1, secondColon), 10);
      if (!Number.isFinite(lineNum) || lineNum <= 0) continue;
      const snippet = rawLine.slice(secondColon + 1).trim();
      if (!containsWholeIdentifier(snippet, symbolName)) continue;
      hits.push({
        file: matchedPath,
        line: lineNum,
        symbol: symbolName,
        snippet: snippet.length > 100 ? `${snippet.slice(0, 100)}...` : snippet,
      });
      if (hits.length >= MAX_CALLERS) break;
    }
    return hits;
  } catch {
    return [];
  } finally {
    if (timer) clearTimeout(timer);
    signal?.removeEventListener("abort", onAbort);
  }
}

export async function computeRippleChecklist(
  input: RippleChecklistInput,
): Promise<string | undefined> {
  const changes = detectChangedExportedSignatures(input.filePath, input.before, input.after);
  if (changes.length === 0) return undefined;

  const absFile = isAbsolute(input.filePath)
    ? resolve(input.filePath)
    : resolve(input.cwd, input.filePath);

  const selectedChanges = changes.slice(0, MAX_CHANGED_SYMBOLS);
  const callers: CallerHit[] = [];
  const seen = new Set<string>();

  for (const change of selectedChanges) {
    if (callers.length >= MAX_CALLERS) break;
    let found: CallerHit[] = [];
    if (input.diagnostics?.queryLsp && change.afterSig !== REMOVED) {
      found = await queryLspCallers(absFile, input.after, change, input.diagnostics, input.signal);
    }
    if (found.length === 0) {
      found = await queryRgCallers(input.cwd, absFile, change.name, input.signal);
    }
    for (const hit of found) {
      if (input.visited?.(hit.file)) continue;
      const key = `${hit.file}:${hit.line}:${hit.symbol}`;
      if (seen.has(key)) continue;
      seen.add(key);
      callers.push(hit);
      if (callers.length >= MAX_CALLERS) break;
    }
  }

  if (callers.length === 0) return undefined;

  const relSource = relative(input.cwd, absFile).replaceAll("\\", "/");
  const lines: string[] = [
    "## Unvisited Callers Checklist",
    "",
    `Changed exported signatures in \`${relSource}\`:`,
    ...selectedChanges.map((c) => `- \`${c.name}\`: \`${c.beforeSig}\` -> \`${c.afterSig}\``),
    "",
    "External callers to verify:",
    ...callers.map((hit) => {
      const relHit = relative(input.cwd, hit.file).replaceAll("\\", "/");
      const detail = hit.snippet.length > 0 ? `: \`${hit.snippet}\`` : "";
      return `- [ ] \`${relHit}:${hit.line}\` (\`${hit.symbol}\`)${detail}`;
    }),
  ];
  return lines.join("\n");
}
