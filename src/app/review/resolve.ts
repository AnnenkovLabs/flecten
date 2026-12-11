import { join } from "node:path";
import type { ReviewTarget } from "../../../shared/review";
import type { ReviewNote, ReviewSkipReason } from "../../../shared/review-run";
import { changeIntent, dirtyOverlap, projectRules, readChange } from "./change";
import { classifyPathSkip, isFileTooLarge, listProjectFiles, MAX_REVIEW_FILES } from "./filters";
import { selectPaths } from "./match";
import {
  type ChangeRange,
  commitOf,
  isGitRepo,
  resolvePreset,
  resolveRange,
  shortRevision,
} from "./refs";
import type { ReviewScope, ScopeFile } from "./scope";
import type { SessionFactsReader } from "./sessions";
import { clip } from "./text";

const SESSION_FILES = 200;
const SESSION_INTENT = 6000;

/** Finds the path patterns that hold a scope the user described in words. */
export type BriefFinder = (text: string) => Promise<readonly string[]>;

interface AreaRead {
  files: ScopeFile[];
  skipped: Array<{ path: string; reason: ReviewSkipReason }>;
  notes: ReviewNote[];
}

/** Files reviewed as they stand: there is no diff and the whole file is in scope. */
async function readArea(cwd: string, paths: readonly string[]): Promise<AreaRead> {
  const area: AreaRead = { files: [], skipped: [], notes: [] };
  let beyond = 0;
  for (const path of paths) {
    const skip = classifyPathSkip(path);
    if (skip) {
      area.skipped.push({ path, reason: skip });
      continue;
    }
    if (area.files.length >= MAX_REVIEW_FILES) {
      beyond += 1;
      continue;
    }
    const size = await isFileTooLarge(join(cwd, path));
    if (size) area.skipped.push({ path, reason: size });
    else area.files.push({ path, status: "present", additions: 0, deletions: 0 });
  }
  if (beyond > 0) {
    const total = MAX_REVIEW_FILES + beyond;
    area.notes.push({ code: "files-capped", detail: `${total} > ${MAX_REVIEW_FILES}` });
  }
  return area;
}

async function areaScope(
  cwd: string,
  paths: readonly string[],
  signal?: AbortSignal,
): Promise<ReviewScope> {
  const area = await readArea(cwd, paths);
  const rules = await projectRules(cwd, undefined, signal);
  if (rules.trim().length > 0) area.notes.push({ code: "rules" });
  return {
    kind: "area",
    files: area.files,
    deleted: [],
    skipped: area.skipped,
    intent: "",
    rules,
    notes: area.notes,
  };
}

async function changeScope(
  cwd: string,
  range: ChangeRange,
  signal?: AbortSignal,
): Promise<ReviewScope> {
  const read = await readChange(cwd, range, { signal });
  const [intent, rules, overlap, base, head] = await Promise.all([
    changeIntent(cwd, range, signal),
    projectRules(cwd, range.base, signal),
    dirtyOverlap(cwd, range, read.files, signal),
    shortRevision(cwd, range.base, signal),
    shortRevision(cwd, range.head, signal),
  ]);
  const notes = [...read.notes];
  if (overlap > 0) notes.push({ code: "dirty-overlap", detail: String(overlap) });
  if (rules.trim().length > 0) notes.push({ code: "rules" });
  return {
    kind: "change",
    base,
    head,
    detail: range.detail,
    files: read.files,
    deleted: read.deleted,
    skipped: read.skipped,
    intent,
    rules,
    notes,
  };
}

/**
 * The work of one agent session. Its files that differ from HEAD are a change; the files it
 * wrote that are already committed are reviewed as they stand. The requests are the intent.
 */
async function sessionScope(
  cwd: string,
  sessionId: string,
  reader: SessionFactsReader,
  signal?: AbortSignal,
): Promise<ReviewScope> {
  const facts = await reader.facts(sessionId);
  const written = reader.existing(facts).slice(0, SESSION_FILES);
  if (written.length === 0) throw new Error("This session left no files to review.");
  const head = (await isGitRepo(cwd, signal)) ? await commitOf(cwd, "HEAD", signal) : undefined;
  const change = head
    ? await readChange(cwd, { base: head, untracked: true }, { paths: written, signal })
    : { files: [], deleted: [], skipped: [], notes: [] };
  const taken = new Set([...change.files, ...change.skipped].map((item) => item.path));
  const area = await readArea(
    cwd,
    written.filter((path) => !taken.has(path)),
  );
  const rules = await projectRules(cwd, head, signal);
  const notes = [...change.notes, ...area.notes];
  if (rules.trim().length > 0) notes.push({ code: "rules" });
  const changed = change.files.length > 0;
  const files = [...change.files, ...area.files];
  files.sort((left, right) => left.path.localeCompare(right.path));
  return {
    kind: changed ? "change" : "area",
    base: changed ? await shortRevision(cwd, head, signal) : undefined,
    files,
    deleted: [],
    skipped: [...change.skipped, ...area.skipped],
    intent: clip(facts.prompts.join("\n\n"), SESSION_INTENT),
    rules,
    notes,
  };
}

/**
 * Turns a target into the files reviewers cover and what they are told about them. A described
 * scope needs `findBrief`: an agent turns the words into path patterns, code keeps real files.
 */
export async function resolveReviewScope(
  cwd: string,
  target: ReviewTarget,
  reader: SessionFactsReader,
  signal?: AbortSignal,
  findBrief?: BriefFinder,
): Promise<ReviewScope> {
  if (target.kind === "project") return areaScope(cwd, await listProjectFiles(cwd), signal);
  if (target.kind === "paths") {
    const chosen = selectPaths(target.paths, await listProjectFiles(cwd));
    if (chosen.length === 0) throw new Error("No project files match these paths.");
    return areaScope(cwd, chosen, signal);
  }
  if (target.kind === "brief") {
    if (!findBrief) throw new Error("A described scope needs an agent to find its files.");
    const chosen = selectPaths(await findBrief(target.text), await listProjectFiles(cwd));
    if (chosen.length === 0) throw new Error("No project files match this description.");
    return areaScope(cwd, chosen, signal);
  }
  if (target.kind === "session") return sessionScope(cwd, target.sessionId, reader, signal);
  if (target.kind === "range") {
    if (!(await isGitRepo(cwd, signal))) throw new Error("This folder is not a git repository.");
    return changeScope(cwd, await resolveRange(cwd, target.from, target.to, signal), signal);
  }
  const preset = await resolvePreset(cwd, target.kind, signal);
  if (!preset.range) throw new Error(`This review target is not available: ${preset.issue}.`);
  return changeScope(cwd, preset.range, signal);
}
