import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { ReviewNote, ReviewSkipReason } from "../../../shared/review-run";
import { parseUnifiedDiff } from "./diff";
import { classifyPathSkip, isFileTooLarge, MAX_REVIEW_FILES } from "./filters";
import { git } from "./git";
import { type ChangeRange, EMPTY_TREE } from "./refs";
import type { ScopeFile } from "./scope";
import { splitLines } from "./text";

// Paths stay readable (no octal escapes), and no repository setting can run a program.
const QUOTE_OFF = ["-c", "core.quotePath=false"];
const DIFF_OPTIONS = ["--no-color", "--no-ext-diff", "--no-textconv", "-M", "--relative", "-U3"];
const INLINE_PATCH_CHARS = 24_000;
const UNTRACKED_LIMIT = MAX_REVIEW_FILES * 2;
const RULES_BYTES = 64 * 1024;
const INTENT_BYTES = 16 * 1024;

export interface ChangeRead {
  files: ScopeFile[];
  deleted: ScopeFile[];
  skipped: Array<{ path: string; reason: ReviewSkipReason }>;
  notes: ReviewNote[];
}

export interface ChangeStats {
  files: number;
  additions: number;
  deletions: number;
}

function revisions(range: ChangeRange): string[] {
  return range.head ? [range.base, range.head] : [range.base];
}

async function listUntracked(cwd: string, signal?: AbortSignal): Promise<string[]> {
  const listed = await git(cwd, ["ls-files", "--others", "--exclude-standard", "-z"], { signal });
  if (!listed.ok) return [];
  return listed.stdout.split("\0").filter((path) => path.length > 0);
}

function addedPatch(path: string, lines: readonly string[]): string {
  return [
    `diff --git a/${path} b/${path}`,
    "new file mode 100644",
    "--- /dev/null",
    `+++ b/${path}`,
    `@@ -0,0 +1,${lines.length} @@`,
    ...lines.map((line) => `+${line}`),
  ].join("\n");
}

/** An untracked file as an added file of the change, or the reason it is left out. */
async function untrackedFile(cwd: string, path: string): Promise<ScopeFile | ReviewSkipReason> {
  const skip = classifyPathSkip(path) ?? (await isFileTooLarge(join(cwd, path)));
  if (skip) return skip;
  let text: string;
  try {
    text = await readFile(join(cwd, path), "utf8");
  } catch {
    return "missing";
  }
  if (text.includes("\0")) return "binary";
  const lines = splitLines(text);
  return {
    path,
    status: "added",
    additions: lines.length,
    deletions: 0,
    changed: lines.length > 0 ? [[1, lines.length]] : [],
    ...(text.length <= INLINE_PATCH_CHARS ? { patch: addedPatch(path, lines) } : {}),
  };
}

/**
 * Reads a change: tracked files from `git diff`, and untracked files when the range ends at
 * the working tree. `paths` narrows both to the named files.
 */
export async function readChange(
  cwd: string,
  range: ChangeRange,
  options: { paths?: readonly string[] | undefined; signal?: AbortSignal | undefined } = {},
): Promise<ChangeRead> {
  const { paths, signal } = options;
  const args = [...QUOTE_OFF, "diff", ...DIFF_OPTIONS, ...revisions(range), "--"];
  const diff = await git(cwd, paths ? [...args, ...paths] : args, { signal });
  if (!diff.ok) throw new Error(diff.stderr || "Git could not read this change.");
  const read: ChangeRead = { files: [], deleted: [], skipped: [], notes: [] };
  if (diff.truncated) read.notes.push({ code: "diff-truncated" });
  const seen = new Set<string>();
  for (const entry of parseUnifiedDiff(diff.stdout)) {
    seen.add(entry.path);
    const file: ScopeFile = {
      path: entry.path,
      ...(entry.oldPath ? { oldPath: entry.oldPath } : {}),
      status: entry.status,
      additions: entry.additions,
      deletions: entry.deletions,
      changed: entry.changed,
      patch: entry.patch,
    };
    if (entry.status === "deleted") {
      read.deleted.push(file);
      continue;
    }
    let skip: ReviewSkipReason | undefined = entry.binary ? "binary" : classifyPathSkip(entry.path);
    skip ??= await isFileTooLarge(join(cwd, entry.path));
    if (skip) read.skipped.push({ path: entry.path, reason: skip });
    else read.files.push(file);
  }
  if (range.untracked) {
    const wanted = paths ? new Set(paths) : undefined;
    const untracked = (await listUntracked(cwd, signal)).filter(
      (path) => !seen.has(path) && (!wanted || wanted.has(path)),
    );
    for (const path of untracked.slice(0, UNTRACKED_LIMIT)) {
      const result = await untrackedFile(cwd, path);
      if (typeof result === "string") read.skipped.push({ path, reason: result });
      else read.files.push(result);
    }
  }
  read.files.sort((left, right) => left.path.localeCompare(right.path));
  if (read.files.length > MAX_REVIEW_FILES) {
    read.notes.push({ code: "files-capped", detail: `${read.files.length} > ${MAX_REVIEW_FILES}` });
    read.files.length = MAX_REVIEW_FILES;
  }
  return read;
}

/** The size of a change without reading its patches. */
export async function changeStats(
  cwd: string,
  range: ChangeRange,
  signal?: AbortSignal,
): Promise<ChangeStats> {
  const stats: ChangeStats = { files: 0, additions: 0, deletions: 0 };
  const listed = await git(
    cwd,
    [...QUOTE_OFF, "diff", "--numstat", ...DIFF_OPTIONS, ...revisions(range), "--"],
    { signal },
  );
  for (const line of listed.stdout.split("\n")) {
    const cells = line.split("\t");
    if (cells.length < 3) continue;
    stats.files += 1;
    // A binary file reports "-" for both counts.
    stats.additions += Number(cells[0]) || 0;
    stats.deletions += Number(cells[1]) || 0;
  }
  if (range.untracked) {
    const untracked = await listUntracked(cwd, signal);
    stats.files += untracked.filter((path) => classifyPathSkip(path) === undefined).length;
  }
  return stats;
}

/** Commit subjects and bodies of the range, newest first. Untrusted text. */
export async function changeIntent(
  cwd: string,
  range: ChangeRange,
  signal?: AbortSignal,
): Promise<string> {
  const head = range.head ?? "HEAD";
  const commits = range.base === EMPTY_TREE ? head : `${range.base}..${head}`;
  const log = await git(cwd, ["log", "--no-color", "--pretty=format:%s%n%b", "-n", "20", commits], {
    signal,
    maxBytes: INTENT_BYTES,
  });
  return log.ok ? log.stdout.trim() : "";
}

/**
 * The root REVIEW.md. The copy of the base revision wins, so a change cannot rewrite rules
 * that already bind it; a project without a committed copy uses the file on disk.
 */
export async function projectRules(
  cwd: string,
  base?: string,
  signal?: AbortSignal,
): Promise<string> {
  if (base && base !== EMPTY_TREE) {
    const shown = await git(cwd, ["show", `${base}:./REVIEW.md`], {
      signal,
      maxBytes: RULES_BYTES,
    });
    if (shown.ok && shown.stdout.trim().length > 0) return shown.stdout;
  }
  try {
    return (await readFile(join(cwd, "REVIEW.md"), "utf8")).slice(0, RULES_BYTES);
  } catch {
    return "";
  }
}

/** Files of a committed range that the working tree has changed again since. */
export async function dirtyOverlap(
  cwd: string,
  range: ChangeRange,
  files: readonly ScopeFile[],
  signal?: AbortSignal,
): Promise<number> {
  if (!range.head || files.length === 0) return 0;
  const listed = await git(
    cwd,
    [...QUOTE_OFF, "diff", "--name-only", "--no-ext-diff", "--relative", "-z", range.head, "--"],
    { signal },
  );
  if (!listed.ok) return 0;
  const dirty = new Set(listed.stdout.split("\0"));
  return files.filter((file) => dirty.has(file.path)).length;
}
