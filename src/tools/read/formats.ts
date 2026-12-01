import { readdir } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import type { ToolResult } from "../../core/types";
import { isObject } from "../../util/json";
import { readGitignore } from "../glob/gitignore";
import { displayPath } from "../util/paths";

const SKIP_DIRS = new Set([".git", ".flecten-migration", ".flecten-scratch"]);
const MAX_CELL_OUTPUT_CHARS = 2_000;
const PDF_TIMEOUT_MS = 15_000;

export async function readDirectory(
  fullPath: string,
  cwd: string,
  offset: number,
  limit: number,
  signal?: AbortSignal,
): Promise<ToolResult> {
  if (signal?.aborted) return { ok: false, output: "", error: "Read aborted" };
  const matcher = await readGitignore(cwd).catch(() => undefined);
  const relDir = displayPath(cwd, fullPath);
  const rawEntries = await readdir(fullPath, { withFileTypes: true });
  const entries: string[] = [];
  for (const entry of rawEntries) {
    if (SKIP_DIRS.has(entry.name)) continue;
    const rel = relDir === "." ? entry.name : `${relDir}/${entry.name}`;
    if (matcher && (await matcher(rel))) continue;
    entries.push(entry.isDirectory() ? `${entry.name}/` : entry.name);
  }
  entries.sort((a, b) => {
    const aDir = a.endsWith("/");
    const bDir = b.endsWith("/");
    if (aDir !== bDir) return aDir ? -1 : 1;
    return a.localeCompare(b);
  });
  const start = Math.max(0, offset - 1);
  const slice = entries.slice(start, start + limit);
  const header = `Directory ${relDir} (${entries.length} entries):`;
  const body =
    slice.length > 0
      ? slice.map((item, i) => `${start + i + 1}: ${item}`).join("\n")
      : "(empty directory)";
  const more =
    start + slice.length < entries.length
      ? `\n\n[Showing ${slice.length} of ${entries.length} entries. Use offset=${start + slice.length + 1} to continue.]`
      : "";
  return {
    ok: true,
    output: `${header}\n${body}${more}`,
    data: {
      kind: "read",
      path: relDir,
      directory: true,
      totalLines: entries.length,
      start: start + 1,
      end: start + slice.length,
    },
  };
}

function asTextLines(value: unknown): string {
  if (typeof value === "string") return value;
  if (Array.isArray(value))
    return value.filter((item): item is string => typeof item === "string").join("");
  return "";
}

function formatNotebookOutput(out: unknown): string | undefined {
  if (!isObject(out)) return undefined;
  const kind = typeof out.output_type === "string" ? out.output_type : "";
  if (kind === "stream") {
    const text = asTextLines(out.text).trimEnd();
    return text.length > MAX_CELL_OUTPUT_CHARS
      ? `${text.slice(0, MAX_CELL_OUTPUT_CHARS)}... [truncated]`
      : text;
  }
  if (kind === "error") {
    const name = typeof out.ename === "string" ? out.ename : "Error";
    const val = typeof out.evalue === "string" ? out.evalue : "";
    return `${name}: ${val}`;
  }
  if ((kind === "execute_result" || kind === "display_data") && isObject(out.data)) {
    const plain = asTextLines(out.data["text/plain"]).trimEnd();
    const hasImage = Object.keys(out.data).some((mime) => mime.startsWith("image/"));
    if (plain.length > 0) {
      const clipped =
        plain.length > MAX_CELL_OUTPUT_CHARS
          ? `${plain.slice(0, MAX_CELL_OUTPUT_CHARS)}... [truncated]`
          : plain;
      return hasImage ? `${clipped}\n[image output omitted]` : clipped;
    }
    if (hasImage) return "[image output omitted]";
  }
  return undefined;
}

export function formatJupyterNotebook(rawJson: string): string | undefined {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawJson);
  } catch {
    return undefined;
  }
  if (!isObject(parsed) || !Array.isArray(parsed.cells)) return undefined;
  const blocks: string[] = [];
  for (let i = 0; i < parsed.cells.length; i += 1) {
    const cell = parsed.cells[i];
    if (!isObject(cell)) continue;
    const cellType = typeof cell.cell_type === "string" ? cell.cell_type : "raw";
    const execCount = typeof cell.execution_count === "number" ? ` [${cell.execution_count}]` : "";
    const source = asTextLines(cell.source).trimEnd();
    const parts = [`--- Cell ${i + 1} (${cellType}${execCount}) ---`, source];
    if (Array.isArray(cell.outputs) && cell.outputs.length > 0) {
      const rendered = cell.outputs
        .map(formatNotebookOutput)
        .filter((entry): entry is string => typeof entry === "string" && entry.length > 0);
      if (rendered.length > 0) parts.push("[Output]", rendered.join("\n"));
    }
    blocks.push(parts.join("\n"));
  }
  return blocks.join("\n\n");
}

function parsePageRange(raw: string | undefined): {
  first?: number;
  last?: number;
  error?: string;
} {
  if (!raw) return {};
  const trimmed = raw.trim();
  const dash = trimmed.indexOf("-");
  if (dash < 0) {
    const page = Number.parseInt(trimmed, 10);
    if (!Number.isFinite(page) || page < 1 || String(page) !== trimmed) {
      return { error: `Invalid pages value "${raw}". Use a page number ("3") or range ("1-5").` };
    }
    return { first: page, last: page };
  }
  const left = trimmed.slice(0, dash).trim();
  const right = trimmed.slice(dash + 1).trim();
  const first = Number.parseInt(left, 10);
  const last = Number.parseInt(right, 10);
  if (
    !Number.isFinite(first) ||
    !Number.isFinite(last) ||
    first < 1 ||
    last < first ||
    String(first) !== left ||
    String(last) !== right
  ) {
    return { error: `Invalid pages range "${raw}". Use "start-end", for example "1-5".` };
  }
  if (last - first > 25) {
    return {
      error: `Page range "${raw}" exceeds 25 pages per read call. Request a smaller range.`,
    };
  }
  return { first, last };
}

export async function readPdfFile(
  fullPath: string,
  cwd: string,
  pages: string | undefined,
  offset: number,
  limit: number,
  signal?: AbortSignal,
): Promise<ToolResult> {
  const rel = displayPath(cwd, fullPath);
  const range = parsePageRange(pages);
  if (range.error) return { ok: false, output: "", error: range.error };
  const pdftotext = Bun.which("pdftotext");
  if (!pdftotext) {
    return {
      ok: false,
      output: "",
      error: `${rel} is a PDF file, and pdftotext is not installed on this host. Attach the PDF directly or install poppler-utils.`,
    };
  }
  const cmd = [pdftotext, "-layout"];
  if (range.first !== undefined) cmd.push("-f", String(range.first));
  if (range.last !== undefined) cmd.push("-l", String(range.last));
  cmd.push(fullPath, "-");
  const proc = Bun.spawn({ cmd, stdout: "pipe", stderr: "pipe" });
  const abort = () => {
    try {
      proc.kill("SIGKILL");
    } catch {}
  };
  const timer = setTimeout(abort, PDF_TIMEOUT_MS);
  if (signal?.aborted) abort();
  else signal?.addEventListener("abort", abort, { once: true });
  try {
    const [stdout, stderr, code] = await Promise.all([
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
      proc.exited,
    ]);
    if (signal?.aborted) return { ok: false, output: "", error: "Read aborted" };
    if (code !== 0) {
      return {
        ok: false,
        output: "",
        error: `Could not extract text from PDF ${rel}: ${stderr.trim() || `exit ${code}`}`,
      };
    }
    const allLines = stdout
      .split("\n")
      .map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
    const start = Math.max(0, offset - 1);
    const slice = allLines.slice(start, start + limit);
    const numbered = slice.map((line, i) => `${start + i + 1}: ${line}`).join("\n");
    const more =
      start + slice.length < allLines.length
        ? `\n\n[Showing lines ${start + 1}-${start + slice.length} of ${allLines.length}. Use offset=${start + slice.length + 1} or pages="start-end" to continue.]`
        : "";
    return {
      ok: true,
      output: numbered ? `${numbered}${more}` : "(PDF contains no extractable text)",
      data: {
        kind: "read",
        path: rel,
        pdf: true,
        totalLines: allLines.length,
        start: start + 1,
        end: start + slice.length,
      },
    };
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort", abort);
  }
}

export function isPdfSample(sample: Uint8Array): boolean {
  return (
    sample.byteLength >= 5 &&
    sample[0] === 0x25 &&
    sample[1] === 0x50 &&
    sample[2] === 0x44 &&
    sample[3] === 0x46 &&
    sample[4] === 0x2d
  );
}

export function isNotebookPath(path: string): boolean {
  return path.toLowerCase().endsWith(".ipynb");
}

function levenshtein(a: string, b: string): number {
  if (Math.abs(a.length - b.length) > 2) return 3;
  const prev = Array.from({ length: b.length + 1 }, (_, i) => i);
  const curr = new Array<number>(b.length + 1);
  for (let i = 1; i <= a.length; i += 1) {
    curr[0] = i;
    for (let j = 1; j <= b.length; j += 1) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      curr[j] = Math.min((prev[j] ?? 0) + 1, (curr[j - 1] ?? 0) + 1, (prev[j - 1] ?? 0) + cost);
    }
    for (let j = 0; j <= b.length; j += 1) prev[j] = curr[j] ?? 0;
  }
  return prev[b.length] ?? 3;
}

function fileStem(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot).toLowerCase() : name.toLowerCase();
}

export async function missingPathSuggestions(cwd: string, fullPath: string): Promise<string[]> {
  const dir = dirname(fullPath);
  const want = basename(fullPath).toLowerCase();
  const wantStem = fileStem(want);
  let entries: string[];
  try {
    entries = await readdir(dir);
  } catch {
    return [];
  }
  const scored: Array<{ path: string; rank: number }> = [];
  for (const entry of entries) {
    const lower = entry.toLowerCase();
    let rank = 99;
    if (lower === want) rank = 0;
    else if (fileStem(lower) === wantStem && wantStem.length >= 2) rank = 1;
    else if (want.length >= 3 && (lower.includes(want) || want.includes(lower))) rank = 2;
    else if (levenshtein(lower, want) <= 2) rank = 3;
    if (rank < 99) scored.push({ path: displayPath(cwd, join(dir, entry)), rank });
  }
  scored.sort((a, b) => a.rank - b.rank || a.path.localeCompare(b.path));
  return scored.slice(0, 3).map((item) => item.path);
}
