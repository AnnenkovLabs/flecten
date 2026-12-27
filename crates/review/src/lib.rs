//! Code review of a change or an area, and speech recognition.

mod agents;
mod handlers;
mod overview;
mod runner;
mod scope;
mod service;
mod sessions;
mod storage;
mod text;
mod voice;

pub use handlers::commands;
pub use service::{ReviewConfig, ReviewDeps, ReviewService};
pub use voice::{VoiceConfigSource, VoiceService, commands as voice_commands};

/// The deterministic parts of a review, for tests.
pub mod rules {
    pub use crate::agents::parse_report;
    pub use crate::agents::plan::{
        ReviewerPlan, VerifierPlan, plan_reviewers, plan_verifiers, shard_files,
    };
    pub use crate::runner::checks::{
        Candidate, CheckedFile, Dropped, check_candidate, snap_confidence,
    };
    pub use crate::runner::merge::{merge_findings, order_findings};
    pub use crate::scope::diff::{OldLines, parse_unified_diff};
    pub use crate::scope::patterns::{clean_pattern, select_paths};
    pub use crate::scope::refs::{is_release_tag, safe_ref};
    pub use crate::scope::{DiffStatus, ScopeFile};
    pub use crate::sessions::session_facts;
    pub use crate::voice::resolve_python_command;
}
