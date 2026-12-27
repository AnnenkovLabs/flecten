//! Checkpoints around shell commands, whose changes are known only afterwards.

use fl_base::{BoxFuture, Result};
use serde::{Deserialize, Serialize};

use crate::CheckpointGap;

/// How much one shell checkpoint keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellCheckpointLimits {
    pub max_files: u64,
    pub max_bytes: u64,
}

impl Default for ShellCheckpointLimits {
    fn default() -> Self {
        Self {
            max_files: 2000,
            max_bytes: 128 * 1024 * 1024,
        }
    }
}

/// A shell step about to run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellCheckpointRequest {
    pub tool: String,
    pub label: String,
    /// The command as it may be stored, with secrets already protected.
    pub command: String,
    pub session_id: String,
    /// Ignored workspace paths the command deletes; kept on top of the usual snapshot.
    pub include: Vec<String>,
}

/// What a shell step changed. Goes into `data.checkpoint` of its result.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellCheckpointSummary {
    /// Set when the command changed files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub files: u64,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<CheckpointGap>,
    /// Why no checkpoint could be taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
    pub took_ms: u64,
}

/// Ignored files under some paths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IgnoredFiles {
    pub files: u64,
    pub bytes: u64,
    /// More than a checkpoint can keep, so deleting them could not be undone.
    pub over: bool,
    /// A file or a repository under the paths that no snapshot covers, ignored or not.
    pub unsaved: Option<String>,
}

/// The first half of a shell checkpoint.
pub trait ShellCheckpointStep: Send + Sync {
    /// Compares with the start and keeps what changed. Problems are in the summary.
    fn finish(self: Box<Self>) -> BoxFuture<'static, ShellCheckpointSummary>;
}

/// Snapshots around bash, terminal input and background jobs.
pub trait ShellCheckpoints: Send + Sync {
    fn limits(&self) -> ShellCheckpointLimits;

    /// Looks at the workspace before the step.
    fn begin(
        &self,
        request: ShellCheckpointRequest,
    ) -> BoxFuture<'_, Result<Box<dyn ShellCheckpointStep>>>;

    fn ignored<'a>(&'a self, paths: &'a [String]) -> BoxFuture<'a, Result<IgnoredFiles>>;

    /// Why snapshots are off; `None` while they work.
    fn status(&self) -> BoxFuture<'_, Option<String>>;
}
