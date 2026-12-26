//! How many agents a review run starts. The window shows the number before the run.

use crate::review::ReviewMode;

/// Files one swarm reviewer is asked to cover. Larger targets are split into shards.
pub const REVIEW_SHARD_FILES: usize = 12;
/// Hard ceiling of reviewers in one run.
pub const REVIEW_MAX_REVIEWERS: usize = 40;
/// Candidates one verifier judges.
pub const REVIEW_VERIFY_BATCH: usize = 10;
/// Verifier sessions one run may start. Candidates beyond them stay unverified and flagged.
pub const REVIEW_MAX_VERIFIERS: usize = 12;

/// The agents of one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewPlanSize {
    pub shards: usize,
    pub reviewers: usize,
    /// An estimate: the real number follows the candidates reviewers raise.
    pub verifiers: usize,
    pub judges: usize,
    pub total: usize,
}

/// The size of a run.
pub fn review_plan_size(
    mode: ReviewMode,
    lenses: usize,
    models: usize,
    files: usize,
    adversarial_selected: bool,
) -> ReviewPlanSize {
    let lenses = lenses.max(1);
    let size = |shards, reviewers, verifiers, judges| ReviewPlanSize {
        shards,
        reviewers,
        verifiers,
        judges,
        total: reviewers + verifiers + judges,
    };
    match mode {
        ReviewMode::Single => size(1, 1, 0, 0),
        ReviewMode::Panel => size(1, lenses, 1, 0),
        ReviewMode::Swarm => {
            let per_shard = lenses * models.max(1) + usize::from(!adversarial_selected);
            let wanted = files.div_ceil(REVIEW_SHARD_FILES).max(1);
            let shards = wanted.min(REVIEW_MAX_REVIEWERS / per_shard).max(1);
            size(shards, per_shard * shards, shards, 1)
        }
    }
}
