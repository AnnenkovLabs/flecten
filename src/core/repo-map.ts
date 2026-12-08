import type { Dirent } from "node:fs";
import { readdir, readFile, stat } from "node:fs/promises";
import { extname, join, relative } from "node:path";
import { estimateTokens } from "../context/tokenizer";
import { PROFILE_4 } from "../context/types";
import { type CodeSymbol, extractCodeSymbolsForFile } from "../tools/util/code-symbols";

export interface RepoMapOptions {
  readonly maxTokens?: number;
  /** Files whose symbols are listed. */
  readonly maxFiles?: number;
  /** Wall-clock budget for the whole map; the prompt build never waits longer. */
  readonly budgetMs?: number;
}

const DEFAULT_MAX_TOKENS = 1_500;
const DEFAULT_MAX_FILES = 24;
const DEFAULT_BUDGET_MS = 200;
const MAX_ENTRIES = 4_000;
const MAX_DEPTH = 6;
const MAX_FILE_BYTES = 128 * 1024;
const MAX_SYMBOLS_PER_FILE = 8;
const SKIP_DIRS = new Set([
  ".git",
  ".hg",
  ".svn",
  "node_modules",
  "dist",
  "build",
  "out",
  "coverage",
  "vendor",
  "target",
  "__pycache__",
  ".venv",
  "venv",
  ".next",
  ".nuxt",
  ".cache",
  ".turbo",
  ".idea",
  ".vscode",
  ".flecten",
  ".flecten-scratch",
  ".agents",
]);
const SOURCE_EXTS = new Set([
  ".ts",
  ".tsx",
  ".mts",
  ".cts",
  ".js",
  ".jsx",
  ".mjs",
  ".cjs",
  ".py",
  ".rs",
  ".go",
  ".java",
  ".kt",
  ".rb",
  ".php",
  ".c",
  ".h",
  ".cc",
  ".cpp",
  ".hpp",
  ".cs",
  ".swift",
  ".svelte",
  ".vue",
  ".zig",
]);
const RUNTIMES = ["bun", "node", "python3", "pytest", "cargo", "go", "make"] as const;
const PRIORITY_SCRIPTS = ["test", "check", "lint", "build", "typecheck", "dev"] as const;
const ENTRY_STEMS = new Set(["index", "main", "app", "server", "cli", "lib", "mod"]);

function score(relPath: string): number {
  const path = relPath.toLowerCase();
  const segments = path.split("/");
  const base = segments.at(-1) ?? "";
  const dot = base.lastIndexOf(".");
  const stem = dot > 0 ? base.slice(0, dot) : base;
  let value = 50 - segments.length * 4;
  if (
    ["src/", "lib/", "app/", "packages/", "cmd/", "internal/"].some((root) => path.startsWith(root))
  ) {
    value += 20;
  }
  if (ENTRY_STEMS.has(stem)) value += 15;
  const test =
    segments.some((part) => part === "test" || part === "tests" || part === "__tests__") ||
    base.includes(".test.") ||
    base.includes(".spec.") ||
    base.startsWith("test_");
  return test ? value - 30 : value;
}

const SCAN_BATCH_SIZE = 16;

async function scanSources(cwd: string, deadline: number): Promise<string[]> {
  const files: string[] = [];
  let level: Array<{ dir: string; depth: number }> = [{ dir: cwd, depth: 0 }];
  let visited = 0;
  while (level.length > 0 && visited < MAX_ENTRIES && performance.now() < deadline) {
    const nextLevel: Array<{ dir: string; depth: number }> = [];
    for (let offset = 0; offset < level.length; offset += SCAN_BATCH_SIZE) {
      if (visited >= MAX_ENTRIES || performance.now() >= deadline) break;
      const batch = level.slice(offset, offset + SCAN_BATCH_SIZE);
      const listings = await Promise.all(
        batch.map(async (current) => {
          try {
            const entries = await readdir(current.dir, { withFileTypes: true });
            entries.sort((left, right) => left.name.localeCompare(right.name));
            return { current, entries };
          } catch {
            return { current, entries: [] as Dirent[] };
          }
        }),
      );
      for (const { current, entries } of listings) {
        for (const entry of entries) {
          visited += 1;
          if (entry.isDirectory()) {
            if (!SKIP_DIRS.has(entry.name) && current.depth < MAX_DEPTH) {
              nextLevel.push({ dir: join(current.dir, entry.name), depth: current.depth + 1 });
            }
          } else if (entry.isFile() && SOURCE_EXTS.has(extname(entry.name).toLowerCase())) {
            files.push(relative(cwd, join(current.dir, entry.name)).replaceAll("\\", "/"));
          }
        }
      }
    }
    level = nextLevel;
  }
  return files;
}

async function packageScripts(cwd: string): Promise<string[]> {
  try {
    const parsed = JSON.parse(await readFile(join(cwd, "package.json"), "utf8")) as {
      scripts?: Record<string, unknown>;
    };
    const scripts = parsed.scripts ?? {};
    const names = [
      ...PRIORITY_SCRIPTS.filter((name) => typeof scripts[name] === "string"),
      ...Object.keys(scripts).filter(
        (name) =>
          typeof scripts[name] === "string" &&
          !(PRIORITY_SCRIPTS as readonly string[]).includes(name),
      ),
    ];
    return names.slice(0, 8);
  } catch {
    return [];
  }
}

const MAX_CACHED_FILES = 512;
const symbolCache = new Map<string, { mtimeMs: number; size: number; names: string[] }>();

async function topSymbols(cwd: string, relPath: string): Promise<string[]> {
  const path = join(cwd, relPath);
  try {
    const { size, mtimeMs } = await stat(path);
    if (size > MAX_FILE_BYTES) return [];
    // Parsing a file costs milliseconds, a stat costs microseconds: unchanged files are never parsed twice.
    const cached = symbolCache.get(path);
    if (cached && cached.size === size && cached.mtimeMs === mtimeMs) return cached.names;
    const symbols = extractCodeSymbolsForFile(path, (await readFile(path, "utf8")).split("\n"));
    const exported = symbols.filter((symbol) => (symbol as { exported?: boolean }).exported);
    const chosen: readonly CodeSymbol[] = exported.length > 0 ? exported : symbols;
    const names = [
      ...new Set(chosen.filter((symbol) => symbol.kind !== "method").map((s) => s.name)),
    ].slice(0, MAX_SYMBOLS_PER_FILE);
    if (symbolCache.size >= MAX_CACHED_FILES) symbolCache.clear();
    symbolCache.set(path, { mtimeMs, size, names });
    return names;
  } catch {
    return [];
  }
}

/**
 * Compact repository map for the first turn: runtimes, package scripts, the highest-ranked
 * source files and their exported symbols. Built once per prompt under a hard time and token
 * budget, so it costs a few blind exploration turns less and never delays the session start.
 */
export async function buildStartupRepoMap(
  cwd: string,
  options: RepoMapOptions = {},
): Promise<string | undefined> {
  const maxTokens = options.maxTokens ?? DEFAULT_MAX_TOKENS;
  const maxFiles = options.maxFiles ?? DEFAULT_MAX_FILES;
  const deadline = performance.now() + (options.budgetMs ?? DEFAULT_BUDGET_MS);
  const [sources, scripts] = await Promise.all([scanSources(cwd, deadline), packageScripts(cwd)]);
  if (sources.length === 0) return undefined;
  const runtimes = RUNTIMES.filter((name) => Bun.which(name) !== null);
  const header = [
    "## Repository Map",
    "Snapshot from session start, ranked and truncated. Use glob, grep and read for current details.",
    ...(runtimes.length > 0 ? [`Runtimes: ${runtimes.join(", ")}`] : []),
    ...(scripts.length > 0 ? [`Package scripts: ${scripts.join(", ")}`] : []),
    "",
  ];
  const text = header.join("\n");
  const ranked = sources.sort(
    (left, right) => score(right) - score(left) || left.localeCompare(right),
  );
  const symbolCandidates =
    performance.now() < deadline ? ranked.slice(0, maxFiles) : ([] as string[]);
  const symbolLists = await Promise.all(
    symbolCandidates.map((relPath) => topSymbols(cwd, relPath)),
  );
  let tokens = estimateTokens(text, PROFILE_4).tokens;
  const lines = [text];
  for (const [index, relPath] of ranked.entries()) {
    const symbols = symbolLists[index] ?? [];
    const entry = symbols.length > 0 ? `- ${relPath}: ${symbols.join(", ")}` : `- ${relPath}`;
    const entryTokens = estimateTokens(entry, PROFILE_4).tokens + 1;
    if (tokens + entryTokens > maxTokens) break;
    lines.push(entry);
    tokens += entryTokens;
  }
  return lines.join("\n");
}

const SNAPSHOT_TTL_MS = 10 * 60_000;
const MAX_SNAPSHOTS = 64;

interface RepoMapSnapshot {
  text: Promise<string | undefined>;
  builtAt: number;
  refreshing: boolean;
}

const snapshots = new Map<string, RepoMapSnapshot>();

/**
 * The repository map of a workspace as one process-wide snapshot. A run reuses it instead of
 * walking and parsing the tree before every message, and its text stays byte-identical between
 * runs, so a file created by the previous turn no longer rewrites the cached prompt prefix of
 * every open chat. A snapshot older than ten minutes is rebuilt in the background and swapped in
 * for the next run.
 */
export function startupRepoMap(cwd: string, now: number = Date.now()): Promise<string | undefined> {
  const current = snapshots.get(cwd);
  if (!current) {
    if (snapshots.size >= MAX_SNAPSHOTS) snapshots.clear();
    const snapshot: RepoMapSnapshot = {
      text: buildStartupRepoMap(cwd),
      builtAt: now,
      refreshing: false,
    };
    snapshots.set(cwd, snapshot);
    return snapshot.text;
  }
  if (!current.refreshing && now - current.builtAt >= SNAPSHOT_TTL_MS) {
    current.refreshing = true;
    void buildStartupRepoMap(cwd)
      .then((text) => {
        current.text = Promise.resolve(text);
        current.builtAt = Date.now();
      })
      .catch(() => undefined)
      .finally(() => {
        current.refreshing = false;
      });
  }
  return current.text;
}
