import type { BuiltinLensId, ReviewPresetKind } from "../../../../shared/review";
import type {
  ReviewOverview,
  ReviewPreset,
  ReviewSuggestions,
} from "../../../../shared/review-run";

/** What the setup form points at. `range` and `brief` read the text the user typed. */
export type ReviewChoice = ReviewPresetKind | "project" | "range" | "paths" | "session" | "brief";

/** How the scope is picked: from recent changes, from the agent's picks, or in own words. */
export type ScopeTab = "changes" | "picks" | "brief";

/** Why a review cannot start. */
export type StartIssue = "range" | "brief" | "scope" | "session" | "preset" | "running";

/** Lenses always on the board. Other built-in lenses appear on request or while they are on. */
export const PRIMARY_LENSES: readonly BuiltinLensId[] = [
  "correctness",
  "security",
  "performance",
  "maintainability",
  "tests",
];

/** Suggestions older than this are made again when the tab opens. */
export const SUGGESTIONS_TTL_MS = 6 * 60 * 60 * 1000;

/** Change presets from the oldest starting point to the newest: the order of the change rail. */
const RAIL_ORDER: readonly ReviewPresetKind[] = [
  "since-release",
  "branch",
  "unpushed",
  "last-commit",
  "uncommitted",
];

/** Presets whose change runs on into the working tree, uncommitted work included. */
const REACHES_TREE: Record<ReviewPresetKind, boolean> = {
  "since-release": true,
  branch: true,
  unpushed: false,
  "last-commit": false,
  uncommitted: true,
};

const MAX_PATHS = 60;

/** The tab a choice belongs to. */
export function tabOf(choice: ReviewChoice): ScopeTab {
  if (choice === "brief") return "brief";
  if (choice === "paths" || choice === "session" || choice === "project") return "picks";
  return "changes";
}

/** The presets that can start here, in rail order. Presets that cannot start are left out. */
export function changeStations(presets: readonly ReviewPreset[]): ReviewPreset[] {
  const ready: ReviewPreset[] = [];
  for (const kind of RAIL_ORDER) {
    const preset = presets.find((item) => item.kind === kind);
    if (preset && !preset.issue) ready.push(preset);
  }
  return ready;
}

/**
 * The stretch of the rail a station covers, as station indexes: from its starting point to
 * where the change ends, the working tree or the last commit.
 */
export function railSpan(
  kinds: readonly ReviewPresetKind[],
  active: number,
): { from: number; to: number } | null {
  const kind = kinds[active];
  if (!kind) return null;
  if (REACHES_TREE[kind]) return { from: active, to: kinds.length - 1 };
  return { from: active, to: Math.max(active, kinds.indexOf("last-commit")) };
}

/** Suggestions are made again when missing, failed, old, or older than the latest agent work. */
export function suggestionsStale(
  suggestions: ReviewSuggestions | null,
  overview: ReviewOverview | null,
  now: number,
): boolean {
  if (!suggestions || suggestions.status === "failed") return true;
  if (suggestions.status === "running") return false;
  const made = Date.parse(suggestions.generatedAt ?? "");
  if (Number.isNaN(made) || now - made > SUGGESTIONS_TTL_MS) return true;
  return (overview?.sessions ?? []).some((session) => Date.parse(session.updatedAt) > made);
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

/** The paths of a suggested area as the engine accepts them: trimmed, unique, capped. */
export function areaPaths(paths: readonly string[]): string[] {
  const kept: string[] = [];
  for (const path of paths) {
    const clean = path.trim();
    if (clean && !kept.includes(clean)) kept.push(clean);
  }
  return kept.slice(0, MAX_PATHS);
}
