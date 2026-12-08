import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";

export interface NativeTokenEstimate {
  tokens: number;
  confidence: number;
}

export interface NativeDictionaryEntryInput {
  id: string;
  isLocal: boolean;
  term: string;
  aliases: string[];
}

export interface NativeDictionaryHit {
  slot: number;
  matchedAlias: string;
}

export interface NativeDictionaryIndex {
  matchPrompt(prompt: string): NativeDictionaryHit[];
}

export interface NativeBm25Match {
  index: number;
  score: number;
}

export interface NativeDiffLine {
  kind: "ctx" | "add" | "del";
  oldLine: number | null;
  newLine: number | null;
  text: string;
}

export interface NativeDiffHunk {
  header: string;
  lines: NativeDiffLine[];
}

export interface NativeDiffResult {
  add: number;
  del: number;
  hunks: NativeDiffHunk[];
}

export interface NativeAddon {
  estimateTokens(text: string, charsPerToken: number): NativeTokenEstimate;
  NativeDictionaryIndex: new (entries: NativeDictionaryEntryInput[]) => NativeDictionaryIndex;
  findBm25LinesInFile(
    lines: readonly string[],
    queryTerms: readonly string[],
    filePath?: string,
  ): NativeBm25Match[];
  diffText(oldText: string, newText: string): NativeDiffResult;
}

const ADDON_FILENAME = "flecten-native.node";

let loaded = false;
let cached: NativeAddon | null = null;

function addonCandidates(): string[] {
  const candidates: string[] = [];
  const explicit = process.env.FLECTEN_NATIVE_PATH?.trim();
  if (explicit) candidates.push(explicit);
  // Packaged desktop and compiled dist/flecten-agent place the addon right beside the executable.
  candidates.push(join(dirname(process.execPath), ADDON_FILENAME));
  // Development runs (bun run / bun test) resolve relative to the repository dist directory.
  if (typeof import.meta.dir === "string" && !import.meta.dir.startsWith("/$bunfs")) {
    candidates.push(resolve(import.meta.dir, "../../dist", ADDON_FILENAME));
  }
  candidates.push(join(process.cwd(), "dist", ADDON_FILENAME));
  return candidates;
}

/** Loads the optional compiled Rust N-API addon once; returns null when unavailable or disabled. */
export function nativeAddon(): NativeAddon | null {
  if (process.env.FLECTEN_DISABLE_NATIVE === "1") return null;
  if (loaded) return cached;
  loaded = true;
  const require = createRequire(import.meta.url);
  for (const candidate of addonCandidates()) {
    if (!existsSync(candidate)) continue;
    try {
      cached = require(candidate) as NativeAddon;
      return cached;
    } catch {
      // Fall through to the next candidate or pure TypeScript implementation.
    }
  }
  return null;
}
