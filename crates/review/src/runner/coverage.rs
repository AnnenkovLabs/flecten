//! The ledger of what a run covers and what was read.

use fl_proto_services::review_run::{
    ReviewCoverage, ReviewRun, ReviewScopeInfo, ReviewSkipReason, ReviewSkipped,
};

use super::reviewers::ReviewersResult;
use crate::scope::{ReviewScope, ScopeFile};

const LISTED: usize = 60;

fn coverage(total: usize, unreviewed: Vec<String>, skipped: Vec<ReviewSkipped>) -> ReviewCoverage {
    ReviewCoverage {
        total: total as u64,
        reviewed: 0,
        unreviewed_count: unreviewed.len() as u64,
        skipped_count: skipped.len() as u64,
        unreviewed: unreviewed.into_iter().take(LISTED).collect(),
        skipped: skipped.into_iter().take(LISTED).collect(),
    }
}

/// Writes what the scope holds; nothing is read yet.
pub(super) fn describe_scope(run: &mut ReviewRun, scope: &ReviewScope) {
    let deleted = |files: &[ScopeFile]| files.iter().map(|file| file.deletions).sum::<u64>();
    run.scope = Some(ReviewScopeInfo {
        kind: scope.kind,
        base: scope.base.clone().filter(|s| !s.is_empty()),
        head: scope.head.clone().filter(|s| !s.is_empty()),
        detail: scope.detail.clone().filter(|s| !s.is_empty()),
        files: scope.files.len() as u64,
        additions: scope.files.iter().map(|file| file.additions).sum(),
        deletions: deleted(&scope.files) + deleted(&scope.deleted),
    });
    run.notes.extend(scope.notes.iter().cloned());
    let paths = scope.files.iter().map(|file| file.path.clone()).collect();
    run.coverage = coverage(scope.files.len(), paths, scope.skipped.clone());
}

/// Writes what was read and returns how many files were left unread.
pub(super) fn finish_coverage(
    run: &mut ReviewRun,
    scope: &ReviewScope,
    stage: &ReviewersResult,
) -> usize {
    let mut unreviewed = Vec::new();
    let mut skipped = scope.skipped.clone();
    for file in &scope.files {
        if stage.reviewed.contains(&file.path) {
            continue;
        }
        match stage.declared.get(&file.path) {
            None => unreviewed.push(file.path.clone()),
            Some(detail) => skipped.push(ReviewSkipped {
                path: file.path.clone(),
                reason: ReviewSkipReason::Declared,
                detail: (!detail.is_empty()).then(|| detail.clone()),
            }),
        }
    }
    let unread = unreviewed.len() + skipped.len() - scope.skipped.len();
    run.coverage = coverage(scope.files.len(), unreviewed, skipped);
    run.coverage.reviewed = (scope.files.len() - unread) as u64;
    unread
}
