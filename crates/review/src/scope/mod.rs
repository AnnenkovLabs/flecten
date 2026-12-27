//! What a review target covers: its files and what reviewers are told about them.

mod change;
pub(crate) mod diff;
mod filters;
mod git;
pub(crate) mod patterns;
pub(crate) mod refs;
mod resolve;
mod source;

use fl_proto_services::review_run::{ReviewNote, ReviewScopeKind, ReviewSkipReason, ReviewSkipped};

pub(crate) use change::change_stats;
pub(crate) use filters::{classify_path_skip, list_project_files, reviewable_files};
pub(crate) use git::{GitOptions, git, git_line};
pub(crate) use refs::repository_refusal;
pub(crate) use resolve::resolve_review_scope;
pub(crate) use source::read_source;

/// How a change touched a file; `Present` marks a file reviewed as it stands, without a diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Present,
}

impl DiffStatus {
    /// The word the model reads.
    pub fn as_str(self) -> &'static str {
        match self {
            DiffStatus::Added => "added",
            DiffStatus::Modified => "modified",
            DiffStatus::Deleted => "deleted",
            DiffStatus::Renamed => "renamed",
            DiffStatus::Present => "present",
        }
    }
}

/// One file of a target.
#[derive(Debug, Clone, PartialEq)]
pub struct ScopeFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: DiffStatus,
    pub additions: u64,
    pub deletions: u64,
    /// Changed line ranges of the current file; `None` when the whole file is in scope.
    pub changed: Option<Vec<(u64, u64)>>,
    pub patch: Option<String>,
}

impl ScopeFile {
    pub(crate) fn present(path: String) -> Self {
        Self {
            path,
            old_path: None,
            status: DiffStatus::Present,
            additions: 0,
            deletions: 0,
            changed: None,
            patch: None,
        }
    }
}

/// A resolved target.
#[derive(Debug, Clone)]
pub(crate) struct ReviewScope {
    pub kind: ReviewScopeKind,
    pub base: Option<String>,
    pub head: Option<String>,
    pub detail: Option<String>,
    /// Files a reviewer can open, sorted by path.
    pub files: Vec<ScopeFile>,
    /// Files the change removed: their patch is shown, there is nothing to open.
    pub deleted: Vec<ScopeFile>,
    pub skipped: Vec<ReviewSkipped>,
    /// Commit messages or the session request. Untrusted.
    pub intent: String,
    /// The rules files at the root, read from the base revision.
    pub rules: String,
    pub notes: Vec<ReviewNote>,
}

pub(crate) fn skipped(path: impl Into<String>, reason: ReviewSkipReason) -> ReviewSkipped {
    ReviewSkipped {
        path: path.into(),
        reason,
        detail: None,
    }
}
