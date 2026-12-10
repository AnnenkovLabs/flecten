import type { ReviewPresetKind } from "../../../../shared/review";

/** What the setup form points at. `range` and `paths` read the text the user typed. */
export type ReviewChoice = ReviewPresetKind | "project" | "range" | "paths" | "session";

/** Why a review cannot start. */
export type StartIssue = "range" | "paths" | "session" | "preset" | "running";

const MAX_PATHS = 60;

/** Folders, files and globs separated by commas or line breaks. */
export function parsePaths(text: string): string[] {
  const paths: string[] = [];
  for (const part of text.replaceAll("\n", ",").split(",")) {
    const path = part.trim();
    if (path && !paths.includes(path)) paths.push(path);
  }
  return paths.slice(0, MAX_PATHS);
}

/** One revision, `a..b`, or two revisions separated by a space. */
export function parseRange(text: string): { from: string; to?: string } | null {
  const parts: string[] = [];
  for (const part of text.replaceAll("\t", " ").split(" ")) {
    if (part.trim()) parts.push(part.trim());
  }
  const [from, to] = parts;
  if (!from || parts.length > 2) return null;
  return to ? { from, to } : { from };
}
