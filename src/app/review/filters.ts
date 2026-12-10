import { stat } from "node:fs/promises";
import type { ReviewSkipReason } from "../../../shared/review-run";
import { listWorkspaceFiles } from "../workspace";
import { isBinaryExtension, isIgnoredPath, SEARCH_IGNORED_FILES } from "../workspace-ignore";

export const MAX_REVIEW_FILE_BYTES = 256 * 1024;
export const MAX_REVIEW_FILES = 400;

const JUNK_FILES = new Set([".ds_store", "thumbs.db"]);
const GENERATED_ENDINGS = [".min.js", ".min.css", ".js.map", ".css.map", ".d.ts.map"];

function fileName(rel: string): string {
  const slash = rel.lastIndexOf("/");
  return slash < 0 ? rel : rel.slice(slash + 1);
}

/** Why a path is left out of a review, or undefined when reviewers should read it. */
export function classifyPathSkip(rel: string): ReviewSkipReason | undefined {
  if (isIgnoredPath(rel)) return "vendored";
  const name = fileName(rel).toLowerCase();
  if (JUNK_FILES.has(name)) return "binary";
  if (SEARCH_IGNORED_FILES.has(name)) return "lock";
  if (name.includes(".generated.") || GENERATED_ENDINGS.some((ending) => name.endsWith(ending))) {
    return "generated";
  }
  if (isBinaryExtension(rel)) return "binary";
  return undefined;
}

/**
 * Files of the project, sorted: tracked ones and untracked ones git does not ignore, or a
 * bounded walk outside a repository. Dependency and build directories are never listed.
 */
export async function listProjectFiles(cwd: string, limit = 5000): Promise<string[]> {
  const index = await listWorkspaceFiles(cwd);
  return index.files.slice(0, limit);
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
