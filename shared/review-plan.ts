import type { ReviewMode } from "./review";

/** Files one swarm reviewer is asked to cover. Larger targets are split into shards. */
export const REVIEW_SHARD_FILES = 12;
/** Hard ceiling of reviewers in one run. */
export const REVIEW_MAX_REVIEWERS = 40;
/** Candidates one verifier judges. */
export const REVIEW_VERIFY_BATCH = 10;
/** Verifier sessions one run may start. Candidates beyond them stay unverified and flagged. */
export const REVIEW_MAX_VERIFIERS = 12;

export interface ReviewPlanSize {
  shards: number;
  reviewers: number;
  verifiers: number;
  judges: number;
  total: number;
}

/**
 * How many agents a run starts. The interface shows the number before the run and the planner
 * builds the run from the same function, so both sides agree. Verifiers are an estimate: their
 * real number follows the candidates reviewers raise.
 */
export function reviewPlanSize(
  mode: ReviewMode,
  lenses: number,
  models: number,
  files: number,
  adversarialSelected = false,
): ReviewPlanSize {
  const lensCount = Math.max(1, lenses);
  if (mode === "single") return { shards: 1, reviewers: 1, verifiers: 0, judges: 0, total: 1 };
  if (mode === "panel") {
    return { shards: 1, reviewers: lensCount, verifiers: 1, judges: 0, total: lensCount + 1 };
  }
  const perShard = lensCount * Math.max(1, models) + (adversarialSelected ? 0 : 1);
  const wanted = Math.max(1, Math.ceil(Math.max(0, files) / REVIEW_SHARD_FILES));
  const shards = Math.max(1, Math.min(wanted, Math.floor(REVIEW_MAX_REVIEWERS / perShard)));
  const reviewers = perShard * shards;
  return { shards, reviewers, verifiers: shards, judges: 1, total: reviewers + shards + 1 };
}
