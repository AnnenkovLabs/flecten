import { readdir, stat } from "node:fs/promises";
import { join } from "node:path";
import type { ReviewSkipReason } from "../../../shared/review-run";

export const MAX_REVIEW_FILE_BYTES = 256 * 1024;
export const MAX_REVIEW_FILES = 400;

const LOCK_FILES = new Set([
  "bun.lock",
  "bun.lockb",
  "package-lock.json",
  "yarn.lock",
  "pnpm-lock.yaml",
  "Cargo.lock",
  "poetry.lock",
  "Gemfile.lock",
  "composer.lock",
  "go.sum",
]);

const VENDORED_DIRS = new Set([
  "node_modules",
  ".git",
  ".flecten",
  "dist",
  "build",
  "out",
  "coverage",
  "vendor",
  "target",
  ".next",
  ".svelte-kit",
  "__pycache__",
  ".venv",
]);

const BINARY_EXTS = new Set([
  ".png",
  ".jpg",
  ".jpeg",
  ".gif",
  ".webp",
  ".ico",
  ".bmp",
  ".avif",
  ".pdf",
  ".zip",
  ".tar",
  ".gz",
  ".7z",
  ".wasm",
  ".exe",
  ".dll",
  ".so",
  ".dylib",
  ".ttf",
  ".otf",
  ".woff",
  ".woff2",
  ".mp3",
  ".mp4",
  ".wav",
  ".ogg",
  ".bin",
]);

function fileName(rel: string): string {
  const slash = rel.lastIndexOf("/");
  return slash < 0 ? rel : rel.slice(slash + 1);
}

function fileExt(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot).toLowerCase();
}

export function classifyPathSkip(rel: string): ReviewSkipReason | undefined {
  const parts = rel.split("/");
  for (const part of parts) {
    if (VENDORED_DIRS.has(part)) return "vendored";
  }
  const name = fileName(rel);
  if (LOCK_FILES.has(name)) return "lock";
  if (name.endsWith(".min.js") || name.endsWith(".min.css") || name.includes(".generated.")) {
    return "generated";
  }
  if (BINARY_EXTS.has(fileExt(name))) return "binary";
  return undefined;
}

export async function listProjectFiles(cwd: string, limit = 4000): Promise<string[]> {
  const out: string[] = [];
  const walk = async (relDir: string): Promise<void> => {
    if (out.length >= limit) return;
    const absDir = relDir ? join(cwd, relDir) : cwd;
    let entries: import("node:fs").Dirent[];
    try {
      entries = await readdir(absDir, { withFileTypes: true });
    } catch {
      return;
    }
    entries.sort((a, b) => a.name.localeCompare(b.name));
    for (const entry of entries) {
      if (out.length >= limit) break;
      if (VENDORED_DIRS.has(entry.name)) continue;
      const rel = relDir ? `${relDir}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        await walk(rel);
      } else if (entry.isFile()) {
        out.push(rel);
      }
    }
  };
  await walk("");
  return out;
}

export async function isFileTooLarge(absPath: string): Promise<"large" | "missing" | undefined> {
  try {
    const info = await stat(absPath);
    if (!info.isFile()) return "missing";
    if (info.size > MAX_REVIEW_FILE_BYTES) return "large";
    return undefined;
  } catch {
    return "missing";
  }
}
