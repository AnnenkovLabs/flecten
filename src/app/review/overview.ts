import { existsSync } from "node:fs";
import { join } from "node:path";
import { REVIEW_PRESETS, type ReviewPresetKind } from "../../../shared/review";
import type { ReviewOverview, ReviewPreset } from "../../../shared/review-run";
import { changeStats } from "./change";
import { classifyPathSkip, listProjectFiles } from "./filters";
import { gitLine } from "./git";
import { isGitRepo, resolvePreset } from "./refs";
import type { SessionFactsReader } from "./sessions";

const SESSIONS_SHOWN = 6;

async function presetInfo(
  cwd: string,
  kind: ReviewPresetKind,
  repo: boolean,
  signal?: AbortSignal,
): Promise<ReviewPreset> {
  const none = { kind, files: 0, additions: 0, deletions: 0 };
  if (!repo) return { ...none, issue: "no-git" };
  const preset = await resolvePreset(cwd, kind, signal);
  if (!preset.range) return { ...none, issue: preset.issue, detail: preset.detail };
  const stats = await changeStats(cwd, preset.range, signal);
  return {
    kind,
    ...(stats.files === 0 ? { issue: "empty" as const } : {}),
    ...stats,
    commits: preset.range.commits,
    detail: preset.range.detail,
  };
}

/** What the Review tab shows before a run: what can be reviewed here and how large it is. */
export async function buildReviewOverview(
  cwd: string,
  reader: SessionFactsReader,
  activeRunId?: string,
  signal?: AbortSignal,
): Promise<ReviewOverview> {
  const repo = await isGitRepo(cwd, signal);
  const [branch, presets, sessions, files] = await Promise.all([
    repo ? gitLine(cwd, ["branch", "--show-current"], signal) : undefined,
    Promise.all(REVIEW_PRESETS.map((kind) => presetInfo(cwd, kind, repo, signal))),
    reader.recent(SESSIONS_SHOWN),
    listProjectFiles(cwd),
  ]);
  return {
    git: repo,
    branch,
    presets,
    sessions: sessions.map((item) => ({
      id: item.id,
      title: item.title,
      updatedAt: item.updatedAt,
      files: item.files.length,
    })),
    projectFiles: files.filter((path) => classifyPathSkip(path) === undefined).length,
    rules: existsSync(join(cwd, "REVIEW.md")),
    activeRunId,
  };
}
