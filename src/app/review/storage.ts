import { readdir, readFile, unlink } from "node:fs/promises";
import { join } from "node:path";
import { isReviewRunId, type ReviewTarget } from "../../../shared/review";
import { findingStanding } from "../../../shared/review-findings";
import {
  type ReviewRun,
  type ReviewRunRef,
  ReviewRunSchema,
  type ReviewSuggestions,
  ReviewSuggestionsSchema,
} from "../../../shared/review-run";
import { resolveStateRoot } from "../../store/paths";
import { atomicWrite } from "../../util/atomic";
import { isObject } from "../../util/json";

const DISMISSALS_FILE = "dismissals.json";
const SUGGESTIONS_FILE = "suggestions.json";
const KEPT_RUNS = 60;
const KEPT_DISMISSALS = 200;

/** A finding the user marked as intended. Reviews of this project do not raise it again. */
export interface StoredDismissal {
  file: string;
  title: string;
  createdAt: string;
}

interface WriteQueue {
  tail: Promise<void>;
  version: number;
}

const queues = new Map<string, WriteQueue>();

function reviewsDir(cwd: string): string {
  return join(resolveStateRoot(cwd), "reviews");
}

function runPath(cwd: string, id: string): string {
  if (!isReviewRunId(id)) throw new Error("Invalid review run id.");
  return join(reviewsDir(cwd), `${id}.json`);
}

async function readJson(path: string): Promise<unknown> {
  try {
    return JSON.parse(await readFile(path, "utf8"));
  } catch {
    return undefined;
  }
}

function writeJson(path: string, value: unknown): Promise<void> {
  return atomicWrite(path, `${JSON.stringify(value, null, 2)}\n`);
}

export function targetKey(target: ReviewTarget): string {
  return JSON.stringify(target);
}

export function toRunRef(run: ReviewRun): ReviewRunRef {
  let standing = 0;
  for (const finding of run.findings) {
    const place = findingStanding(finding, run.mode);
    if (place === "finding" || place === "question") standing += 1;
  }
  return {
    id: run.id,
    createdAt: run.createdAt,
    status: run.status,
    mode: run.mode,
    target: run.target,
    round: run.round,
    findings: standing,
    ...(run.score === undefined ? {} : { score: run.score }),
    ...(run.verdict === undefined ? {} : { verdict: run.verdict }),
    incomplete: run.incomplete,
  };
}

/**
 * Persists a run. Saves of one run never overlap, and a save overtaken by a newer one is
 * skipped: the newer one writes the same object in its later state.
 */
export async function saveReviewRun(cwd: string, run: ReviewRun): Promise<void> {
  const path = runPath(cwd, run.id);
  const queue = queues.get(path) ?? { tail: Promise.resolve(), version: 0 };
  queues.set(path, queue);
  queue.version += 1;
  const version = queue.version;
  queue.tail = queue.tail
    .catch(() => undefined)
    .then(async () => {
      if (version === queue.version) await writeJson(path, run);
    })
    .finally(() => {
      if (version === queue.version) queues.delete(path);
    });
  await queue.tail;
}

export async function loadReviewRun(cwd: string, id: string): Promise<ReviewRun | undefined> {
  if (!isReviewRunId(id)) return undefined;
  const parsed = ReviewRunSchema.safeParse(await readJson(runPath(cwd, id)));
  return parsed.success ? parsed.data : undefined;
}

/** The review history, newest first. */
export async function listReviewRuns(cwd: string): Promise<ReviewRunRef[]> {
  const names = await readdir(reviewsDir(cwd)).catch(() => []);
  const refs: ReviewRunRef[] = [];
  for (const name of names) {
    if (!name.endsWith(".json")) continue;
    const run = await loadReviewRun(cwd, name.slice(0, -".json".length));
    if (run) refs.push(toRunRef(run));
  }
  return refs.sort((left, right) => right.createdAt.localeCompare(left.createdAt));
}

export async function deleteReviewRun(cwd: string, id: string): Promise<void> {
  const path = runPath(cwd, id);
  await queues.get(path)?.tail.catch(() => undefined);
  try {
    await unlink(path);
  } catch {
    // A missing file is already deleted.
  }
}

/** Keeps the newest runs. A run that is still going is never removed. */
export async function pruneReviewRuns(cwd: string): Promise<void> {
  const runs = await listReviewRuns(cwd);
  for (const run of runs.slice(KEPT_RUNS)) {
    if (run.status !== "running") await deleteReviewRun(cwd, run.id);
  }
}

export async function nextRoundForTarget(cwd: string, target: ReviewTarget): Promise<number> {
  const key = targetKey(target);
  const runs = await listReviewRuns(cwd);
  return runs.filter((run) => targetKey(run.target) === key).length + 1;
}

export async function loadDismissals(cwd: string): Promise<StoredDismissal[]> {
  const raw = await readJson(join(reviewsDir(cwd), DISMISSALS_FILE));
  if (!Array.isArray(raw)) return [];
  const stored: StoredDismissal[] = [];
  for (const item of raw) {
    if (!isObject(item) || typeof item.file !== "string" || typeof item.title !== "string") {
      continue;
    }
    const createdAt = typeof item.createdAt === "string" ? item.createdAt : "";
    stored.push({ file: item.file, title: item.title, createdAt });
  }
  return stored;
}

function saveDismissals(cwd: string, entries: readonly StoredDismissal[]): Promise<void> {
  return writeJson(join(reviewsDir(cwd), DISMISSALS_FILE), entries.slice(-KEPT_DISMISSALS));
}

export async function rememberDismissals(
  cwd: string,
  entries: readonly { file: string; title: string }[],
): Promise<void> {
  if (entries.length === 0) return;
  const stored = await loadDismissals(cwd);
  const seen = new Set(stored.map((item) => `${item.file}|${item.title}`));
  const createdAt = new Date().toISOString();
  for (const entry of entries) {
    const key = `${entry.file}|${entry.title}`;
    if (seen.has(key)) continue;
    seen.add(key);
    stored.push({ file: entry.file, title: entry.title, createdAt });
  }
  await saveDismissals(cwd, stored);
}

/** Takes back a decision, so the finding can be raised again. */
export async function forgetDismissals(
  cwd: string,
  entries: readonly { file: string; title: string }[],
): Promise<void> {
  const gone = new Set(entries.map((item) => `${item.file}|${item.title}`));
  const stored = await loadDismissals(cwd);
  const kept = stored.filter((item) => !gone.has(`${item.file}|${item.title}`));
  if (kept.length !== stored.length) await saveDismissals(cwd, kept);
}

export async function loadSuggestions(cwd: string): Promise<ReviewSuggestions | undefined> {
  const raw = await readJson(join(reviewsDir(cwd), SUGGESTIONS_FILE));
  const parsed = ReviewSuggestionsSchema.safeParse(raw);
  return parsed.success && parsed.data.status === "ready" ? parsed.data : undefined;
}

export function saveSuggestions(cwd: string, suggestions: ReviewSuggestions): Promise<void> {
  return writeJson(join(reviewsDir(cwd), SUGGESTIONS_FILE), suggestions);
}
