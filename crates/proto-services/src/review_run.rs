//! A review run, its history and what the window offers before one.

use fl_proto::check::{join, number, opt_number};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use crate::review::{
    ReviewLens, ReviewMode, ReviewModel, ReviewPresetKind, ReviewSeverity, ReviewTarget,
    ReviewTriage,
};

str_enum!(ReviewVerification {
    Confirmed = "confirmed", Refuted = "refuted", Unresolved = "unresolved",
    Duplicate = "duplicate", Unverified = "unverified",
});
str_enum!(ReviewJobRole { Reviewer = "reviewer", Verifier = "verifier", Judge = "judge" });
str_enum!(ReviewJobStatus {
    Queued = "queued", Running = "running", Done = "done", Failed = "failed", Stopped = "stopped",
});
str_enum!(ReviewSkipReason {
    Binary = "binary", Generated = "generated", Lock = "lock", Vendored = "vendored",
    Large = "large", Deleted = "deleted", Missing = "missing", Declared = "declared",
    Submodule = "submodule", Secret = "secret",
});
str_enum!(ReviewNoteCode {
    DiffTruncated = "diff-truncated", FilesCapped = "files-capped", DirtyOverlap = "dirty-overlap",
    Rules = "rules", ReviewerFailed = "reviewer-failed", VerifierFailed = "verifier-failed",
    JudgeFailed = "judge-failed", Dropped = "dropped", VerifyCapped = "verify-capped",
    Interrupted = "interrupted", ReviewerNote = "reviewer-note", ListLimited = "list-limited",
    OutsideFolder = "outside-folder",
});
str_enum!(
    /// Ordered from clean to blocking.
    ReviewVerdict { Clean = "clean", Minor = "minor", Attention = "attention", Blocking = "blocking" }
);
str_enum!(ReviewScopeKind { Change = "change", Area = "area" });
str_enum!(ReviewRunStatus { Running = "running", Done = "done", Stopped = "stopped", Failed = "failed" });
str_enum!(ReviewStage {
    Scope = "scope", Review = "review", Verify = "verify", Summary = "summary", Done = "done",
});
str_enum!(ReviewPresetIssue {
    NoGit = "no-git", NoCommits = "no-commits", NoUpstream = "no-upstream",
    NoDefaultBranch = "no-default-branch", OnDefaultBranch = "on-default-branch",
    NoReleaseTag = "no-release-tag", Empty = "empty", GitFailed = "git-failed",
    Shallow = "shallow",
});
str_enum!(ReviewSuggestStatus { Running = "running", Ready = "ready", Failed = "failed" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewSource {
    pub reviewer: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewFinding {
    pub id: String,
    pub title: String,
    pub severity: ReviewSeverity,
    #[serde(serialize_with = "number")]
    pub confidence: f64,
    pub file: String,
    pub start_line: u64,
    pub end_line: u64,
    /// Verbatim quote, at most three lines.
    pub evidence: String,
    /// Problem, trigger, consequence.
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    pub pre_existing: bool,
    /// A built-in lens id or a custom lens title. Empty when the reviewer did not say.
    pub lens: String,
    pub sources: Vec<ReviewSource>,
    /// The quote was found in the file.
    pub anchored: bool,
    /// The range touches changed lines. Always true for an area.
    pub in_change: bool,
    pub verification: ReviewVerification,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<String>,
    pub triage: ReviewTriage,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewJob {
    pub id: String,
    pub role: ReviewJobRole,
    /// Lens of a specialist. Empty for other jobs.
    pub lens: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shard: Option<u64>,
    pub status: ReviewJobStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub findings: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewSkipped {
    pub path: String,
    pub reason: ReviewSkipReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What was and was not read. Lists are capped; the counts are exact.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCoverage {
    pub total: u64,
    pub reviewed: u64,
    pub unreviewed: Vec<String>,
    pub unreviewed_count: u64,
    pub skipped: Vec<ReviewSkipped>,
    pub skipped_count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewNote {
    pub code: ReviewNoteCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewScopeInfo {
    pub kind: ReviewScopeKind,
    /// Short revision of the base, for a change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Short revision of the head. Absent when the change ends at the working tree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The upstream, default branch, release tag or commit subject.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub files: u64,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewUsage {
    #[serde(serialize_with = "number")]
    pub input: f64,
    #[serde(serialize_with = "number")]
    pub output: f64,
    #[serde(serialize_with = "opt_number", skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRun {
    pub id: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    pub status: ReviewRunStatus,
    pub stage: ReviewStage,
    pub target: ReviewTarget,
    pub lenses: Vec<ReviewLens>,
    pub mode: ReviewMode,
    pub models: Vec<ReviewModel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// How many times this target was reviewed, this run included.
    pub round: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<ReviewScopeInfo>,
    pub jobs: Vec<ReviewJob>,
    pub findings: Vec<ReviewFinding>,
    pub coverage: ReviewCoverage,
    pub notes: Vec<ReviewNote>,
    #[serde(serialize_with = "opt_number", skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict: Option<ReviewVerdict>,
    /// A reviewer failed or files were left unread: the run can never be called clean.
    pub incomplete: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub usage: ReviewUsage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One line of the review history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRunRef {
    pub id: String,
    pub created_at: String,
    pub status: ReviewRunStatus,
    pub mode: ReviewMode,
    pub target: ReviewTarget,
    pub round: u64,
    /// Findings and open questions that are still standing.
    pub findings: u64,
    #[serde(serialize_with = "opt_number", skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict: Option<ReviewVerdict>,
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewPreset {
    pub kind: ReviewPresetKind,
    /// Why the preset cannot be started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<ReviewPresetIssue>,
    pub files: u64,
    pub additions: u64,
    pub deletions: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commits: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSessionRef {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    /// Files the session wrote that still exist.
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewDismissal {
    pub file: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewOverview {
    pub git: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub presets: Vec<ReviewPreset>,
    pub sessions: Vec<ReviewSessionRef>,
    pub project_files: u64,
    /// The project has a root REVIEW.md that reviewers follow.
    pub rules: bool,
    /// Git's own words when it refused this repository or failed on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_error: Option<String>,
    /// Findings the user marked as intended; reviews of this project do not raise them.
    #[serde(default)]
    pub dismissals: Vec<ReviewDismissal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_run_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewSuggestedArea {
    pub title: String,
    pub paths: Vec<String>,
    pub reason: String,
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewSuggestedLens {
    pub title: String,
    pub instructions: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSuggestedSession {
    pub session_id: String,
    pub title: String,
    pub files: u64,
    pub verify: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSuggestions {
    pub status: ReviewSuggestStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generated_at: Option<String>,
    pub areas: Vec<ReviewSuggestedArea>,
    pub lenses: Vec<ReviewSuggestedLens>,
    pub sessions: Vec<ReviewSuggestedSession>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Validate for ReviewRun {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.target.validate(&join(path, "target"))?;
        self.lenses.validate(&join(path, "lenses"))?;
        self.models.validate(&join(path, "models"))
    }
}

impl Validate for ReviewSuggestions {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

parsed!(ReviewRun, ReviewSuggestions);
