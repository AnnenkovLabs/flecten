import { mkdir, readdir, readFile, unlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { ReviewTarget } from "../../../shared/review";
import { isReviewRunId } from "../../../shared/review";
import { findingStanding } from "../../../shared/review-findings";
import { type ReviewRun, type ReviewRunRef, ReviewRunSchema } from "../../../shared/review-run";

const REVIEWS_DIR = ".flecten/reviews";
const DISMISSALS_FILE = "dismissals.json";

export interface StoredDismissal {
  file: string;
  title: string;
  createdAt: string;
}

function dirOf(cwd: string): string {
  return join(cwd, REVIEWS_DIR);
}

function runPath(cwd: string, id: string): string {
  if (!isReviewRunId(id)) throw new Error("Invalid review run id.");
  return join(dirOf(cwd), `${id}.json`);
}

export function targetKey(target: ReviewTarget): string {
  return JSON.stringify(target);
}

export function toRunRef(run: ReviewRun): ReviewRunRef {
  let active = 0;
  for (const finding of run.findings) {
    const standing = findingStanding(finding, run.mode);
    if (standing === "finding" || standing === "question") active += 1;
  }
  return {
    id: run.id,
    createdAt: run.createdAt,
    status: run.status,
    mode: run.mode,
    target: run.target,
    round: run.round,
    findings: active,
    ...(run.score === undefined ? {} : { score: run.score }),
    ...(run.verdict === undefined ? {} : { verdict: run.verdict }),
    incomplete: run.incomplete,
  };
}

export async function saveReviewRun(cwd: string, run: ReviewRun): Promise<void> {
  const dir = dirOf(cwd);
  await mkdir(dir, { recursive: true });
  await writeFile(runPath(cwd, run.id), `${JSON.stringify(run, null, 2)}\n`, "utf8");
}

export async function loadReviewRun(cwd: string, id: string): Promise<ReviewRun | undefined> {
  if (!isReviewRunId(id)) return undefined;
  try {
    const raw = JSON.parse(await readFile(runPath(cwd, id), "utf8"));
    const parsed = ReviewRunSchema.safeParse(raw);
    return parsed.success ? parsed.data : undefined;
  } catch {
    return undefined;
  }
}

export async function listReviewRuns(cwd: string): Promise<ReviewRunRef[]> {
  let names: string[];
  try {
    names = await readdir(dirOf(cwd));
  } catch {
    return [];
  }
  const refs: ReviewRunRef[] = [];
  for (const name of names) {
    if (!name.endsWith(".json") || name === DISMISSALS_FILE) continue;
    const id = name.slice(0, -5);
    const run = await loadReviewRun(cwd, id);
    if (run) refs.push(toRunRef(run));
  }
  refs.sort((a, b) => b.createdAt.localeCompare(a.createdAt));
  return refs;
}

export async function deleteReviewRun(cwd: string, id: string): Promise<void> {
  try {
    await unlink(runPath(cwd, id));
  } catch {
    // Missing file is already deleted.
  }
}

export async function nextRoundForTarget(cwd: string, target: ReviewTarget): Promise<number> {
  const key = targetKey(target);
  const runs = await listReviewRuns(cwd);
  let count = 0;
  for (const run of runs) {
    if (targetKey(run.target) === key) count += 1;
  }
  return count + 1;
}

export async function loadDismissals(cwd: string): Promise<StoredDismissal[]> {
  try {
    const raw = JSON.parse(await readFile(join(dirOf(cwd), DISMISSALS_FILE), "utf8"));
    if (!Array.isArray(raw)) return [];
    return raw.filter(
      (item): item is StoredDismissal =>
        Boolean(item) &&
        typeof item === "object" &&
        typeof item.file === "string" &&
        typeof item.title === "string",
    );
  } catch {
    return [];
  }
}

export async function rememberDismissals(
  cwd: string,
  entries: readonly { file: string; title: string }[],
): Promise<void> {
  if (entries.length === 0) return;
  const existing = await loadDismissals(cwd);
  const seen = new Set(existing.map((e) => `${e.file}|${e.title}`));
  const now = new Date().toISOString();
  for (const entry of entries) {
    const key = `${entry.file}|${entry.title}`;
    if (seen.has(key)) continue;
    seen.add(key);
    existing.push({ file: entry.file, title: entry.title, createdAt: now });
  }
  const dir = dirOf(cwd);
  await mkdir(dir, { recursive: true });
  await writeFile(
    join(dir, DISMISSALS_FILE),
    `${JSON.stringify(existing.slice(-200), null, 2)}\n`,
    "utf8",
  );
}
