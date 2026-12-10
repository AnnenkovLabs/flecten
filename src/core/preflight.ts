import type { Dirent } from "node:fs";
import { readdir, readFile, stat } from "node:fs/promises";
import { extname, isAbsolute, join, relative, resolve } from "node:path";
import { estimateTokens } from "../context/tokenizer";
import { PROFILE_4 } from "../context/types";
import type { ReadTracker } from "../tools/util/read-tracker";

export interface PreflightOptions {
  readonly budgetMs?: number;
  readonly maxTokens?: number;
  readonly maxFiles?: number;
}

export interface PreflightBundle {
  readonly text: string;
  readonly detectedCheckCommand?: string | undefined;
  readonly preloadedFiles: readonly string[];
}

const DEFAULT_BUDGET_MS = 150;
const DEFAULT_MAX_TOKENS = 1_200;
const DEFAULT_MAX_FILES = 3;
const MAX_PRELOAD_FILE_BYTES = 12 * 1024;
const MAX_PREVIEW_LINES = 90;
const MAX_SCAN_ENTRIES = 600;
const MAX_SCAN_DEPTH = 5;

const TOOLCHAINS = ["bun", "node", "python3", "pytest", "cargo", "go", "gcc", "make"] as const;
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
  ".cache",
  ".flecten",
  ".flecten-scratch",
  ".agents",
]);
const SOURCE_EXTS = new Set([
  ".ts",
  ".tsx",
  ".mts",
  ".js",
  ".jsx",
  ".mjs",
  ".py",
  ".rs",
  ".go",
  ".java",
  ".c",
  ".h",
  ".cpp",
  ".hpp",
  ".svelte",
  ".json",
  ".toml",
  ".yaml",
  ".yml",
]);
const STOPWORDS = new Set([
  "the",
  "and",
  "for",
  "that",
  "this",
  "with",
  "from",
  "into",
  "make",
  "fix",
  "add",
  "update",
  "change",
  "check",
  "run",
  "file",
  "files",
  "code",
  "error",
  "bug",
  "issue",
  "task",
  "when",
  "should",
  "must",
  "not",
  "all",
  "are",
  "has",
  "have",
  "use",
]);

function isWordChar(code: number): boolean {
  return (
    (code >= 48 && code <= 57) ||
    (code >= 65 && code <= 90) ||
    (code >= 97 && code <= 122) ||
    code === 95 ||
    code === 45
  );
}

function isPathChar(code: number): boolean {
  return isWordChar(code) || code === 46 || code === 47;
}

function stripLeadingPathPunct(text: string): string {
  let cursor = 0;
  while (cursor < text.length) {
    const ch = text[cursor];
    if (ch === "." || ch === "/" || ch === " " || ch === "\t") cursor += 1;
    else break;
  }
  return text.slice(cursor);
}

function extractPromptSignals(prompt: string): { paths: string[]; terms: string[] } {
  const paths = new Set<string>();
  const terms = new Set<string>();
  let index = 0;
  while (index < prompt.length) {
    while (index < prompt.length && !isPathChar(prompt.charCodeAt(index))) index += 1;
    const start = index;
    while (index < prompt.length && isPathChar(prompt.charCodeAt(index))) index += 1;
    if (index <= start) continue;
    const raw = stripLeadingPathPunct(prompt.slice(start, index));
    if (raw.length < 3) continue;
    if (raw.includes("/") || (raw.includes(".") && SOURCE_EXTS.has(extname(raw).toLowerCase()))) {
      paths.add(raw);
    }
    for (const part of raw.split("/")) {
      const dot = part.lastIndexOf(".");
      const stem = dot > 0 ? part.slice(0, dot) : part;
      const lower = stem.toLowerCase();
      if (lower.length >= 3 && !STOPWORDS.has(lower)) terms.add(lower);
      for (const piece of lower.split("_")) {
        if (piece.length >= 3 && !STOPWORDS.has(piece)) terms.add(piece);
      }
      for (const piece of lower.split("-")) {
        if (piece.length >= 3 && !STOPWORDS.has(piece)) terms.add(piece);
      }
    }
  }
  return { paths: [...paths].slice(0, 8), terms: [...terms].slice(0, 24) };
}

async function detectCommands(cwd: string): Promise<{
  commands: string[];
  primaryCheck?: string;
}> {
  const commands: string[] = [];
  let primaryCheck: string | undefined;

  try {
    const pkg = JSON.parse(await readFile(join(cwd, "package.json"), "utf8")) as {
      scripts?: Record<string, unknown>;
      packageManager?: string;
    };
    const scripts = pkg.scripts ?? {};
    const runner =
      (typeof pkg.packageManager === "string" && pkg.packageManager.startsWith("bun")) ||
      Bun.which("bun") !== null
        ? "bun run"
        : "npm run";
    for (const key of ["test", "check", "typecheck", "lint", "build"] as const) {
      if (typeof scripts[key] === "string") {
        const cmd = key === "test" && runner === "bun run" ? "bun test" : `${runner} ${key}`;
        commands.push(`${key}: ${cmd}`);
        if (!primaryCheck && (key === "test" || key === "check" || key === "typecheck")) {
          primaryCheck = cmd;
        }
      }
    }
  } catch {
    // No package.json in workspace root.
  }

  const [hasPyproject, hasCargo, hasGoMod] = await Promise.all([
    stat(join(cwd, "pyproject.toml"))
      .then((s) => s.isFile())
      .catch(() => false),
    stat(join(cwd, "Cargo.toml"))
      .then((s) => s.isFile())
      .catch(() => false),
    stat(join(cwd, "go.mod"))
      .then((s) => s.isFile())
      .catch(() => false),
  ]);

  if (hasPyproject) {
    const cmd = Bun.which("pytest") ? "pytest -q" : "python3 -m pytest -q";
    commands.push(`python: ${cmd}`);
    primaryCheck ??= cmd;
  }
  if (hasCargo) {
    commands.push("rust: cargo test");
    primaryCheck ??= "cargo test";
  }
  if (hasGoMod) {
    commands.push("go: go test ./...");
    primaryCheck ??= "go test ./...";
  }

  return { commands, ...(primaryCheck ? { primaryCheck } : {}) };
}

async function scanCandidateFiles(cwd: string, deadline: number): Promise<string[]> {
  const found: string[] = [];
  let level: Array<{ dir: string; depth: number }> = [{ dir: cwd, depth: 0 }];
  let visited = 0;

  while (level.length > 0 && visited < MAX_SCAN_ENTRIES && performance.now() < deadline) {
    const nextLevel: Array<{ dir: string; depth: number }> = [];
    for (const current of level) {
      if (visited >= MAX_SCAN_ENTRIES || performance.now() >= deadline) break;
      let entries: Dirent[];
      try {
        entries = await readdir(current.dir, { withFileTypes: true });
      } catch {
        continue;
      }
      for (const entry of entries) {
        visited += 1;
        if (entry.isDirectory()) {
          if (!SKIP_DIRS.has(entry.name) && current.depth < MAX_SCAN_DEPTH) {
            nextLevel.push({ dir: join(current.dir, entry.name), depth: current.depth + 1 });
          }
        } else if (entry.isFile() && SOURCE_EXTS.has(extname(entry.name).toLowerCase())) {
          found.push(relative(cwd, join(current.dir, entry.name)).replaceAll("\\", "/"));
        }
      }
    }
    level = nextLevel;
  }
  return found;
}

function scorePath(relPath: string, terms: readonly string[]): number {
  const lower = relPath.toLowerCase();
  let score = 0;
  for (const term of terms) {
    if (lower.includes(term)) score += 4;
  }
  if (lower.startsWith("src/") || lower.startsWith("lib/") || lower.startsWith("app/")) {
    score += 1;
  }
  return score;
}

function isInsideWorkspace(cwd: string, absPath: string): boolean {
  const rel = relative(resolve(cwd), resolve(absPath));
  return rel.length > 0 && !rel.startsWith("..") && !isAbsolute(rel);
}

/**
 * Deterministic zero-step preflight executed locally before Turn 1 (<150ms).
 * Collects toolchain readiness, verification commands, and task-seeded source snippets,
 * pre-registering full-read files into ReadTracker so simple tasks can edit on Turn 1.
 */
export async function buildZeroStepPreflight(
  cwd: string,
  prompt: string,
  reads: ReadTracker,
  options: PreflightOptions = {},
): Promise<PreflightBundle | undefined> {
  const deadline = performance.now() + (options.budgetMs ?? DEFAULT_BUDGET_MS);
  const maxTokens = options.maxTokens ?? DEFAULT_MAX_TOKENS;
  const maxFiles = options.maxFiles ?? DEFAULT_MAX_FILES;
  const signals = extractPromptSignals(prompt);

  const [detected, candidates] = await Promise.all([
    detectCommands(cwd),
    signals.terms.length > 0 || signals.paths.length > 0
      ? scanCandidateFiles(cwd, deadline)
      : Promise.resolve([] as string[]),
  ]);

  const runtimes = TOOLCHAINS.filter((name) => Bun.which(name) !== null);
  const orderedPaths: string[] = [];
  const seen = new Set<string>();

  for (const mentioned of signals.paths) {
    const abs = resolve(cwd, mentioned);
    if (!isInsideWorkspace(cwd, abs)) continue;
    const rel = relative(cwd, abs).replaceAll("\\", "/");
    if (!seen.has(rel)) {
      seen.add(rel);
      orderedPaths.push(rel);
    }
  }

  if (orderedPaths.length < maxFiles && signals.terms.length > 0) {
    const scored = candidates
      .map((rel) => ({ rel, score: scorePath(rel, signals.terms) }))
      .filter((item) => item.score >= 4)
      .sort((a, b) => b.score - a.score || a.rel.localeCompare(b.rel));
    for (const item of scored) {
      if (orderedPaths.length >= maxFiles) break;
      if (!seen.has(item.rel)) {
        seen.add(item.rel);
        orderedPaths.push(item.rel);
      }
    }
  }

  const lines: string[] = ["## Zero-Step Preflight"];
  if (runtimes.length > 0) lines.push(`Toolchains: ${runtimes.join(", ")}`);
  if (detected.commands.length > 0) lines.push(`Commands: ${detected.commands.join(" | ")}`);

  const preloadedFiles: string[] = [];
  let usedTokens = estimateTokens(lines.join("\n"), PROFILE_4).tokens;

  for (const rel of orderedPaths.slice(0, maxFiles)) {
    if (performance.now() >= deadline) break;
    const abs = join(cwd, rel);
    try {
      const info = await stat(abs);
      if (!info.isFile() || info.size === 0 || info.size > MAX_PRELOAD_FILE_BYTES) continue;
      const content = await readFile(abs, "utf8");
      if (content.includes("\0")) continue;
      const fileLines = content.split("\n");
      const preview = fileLines
        .slice(0, MAX_PREVIEW_LINES)
        .map((line, idx) => `${idx + 1}: ${line}`)
        .join("\n");
      const truncatedNote =
        fileLines.length > MAX_PREVIEW_LINES
          ? `\n[${fileLines.length - MAX_PREVIEW_LINES} more lines]`
          : "";
      const block = `\n### Preloaded: ${rel}\n${preview}${truncatedNote}`;
      const blockTokens = estimateTokens(block, PROFILE_4).tokens;
      if (usedTokens + blockTokens > maxTokens) continue;
      reads.record(abs, content);
      preloadedFiles.push(rel);
      lines.push(block);
      usedTokens += blockTokens;
    } catch {
      // Ignore unreadable or non-existent candidate paths.
    }
  }

  if (lines.length === 1) return undefined;
  return {
    text: lines.join("\n"),
    ...(detected.primaryCheck ? { detectedCheckCommand: detected.primaryCheck } : {}),
    preloadedFiles,
  };
}
