//! Checkpoints: the files a step changed, before and after it.

use std::collections::BTreeMap;
use std::path::Path;

use fl_base::{Abort, BoxFuture, Result};
use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

/// One file of a checkpoint; a missing hash means that the file was not there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointFile {
    /// Relative to the workspace, with `/`.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
}

/// Changes a shell checkpoint saw but could not keep within its limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointGap {
    pub files: u64,
    pub bytes: u64,
    pub reason: String,
}

/// A checkpoint, in the shape of its manifest on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    pub id: String,
    /// ISO time.
    pub created_at: String,
    pub label: String,
    pub tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub files: Vec<CheckpointFile>,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finalized_at: Option<String>,
    /// When the shell command behind it began: what changed up to `created_at` is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// The shell command that made the changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Set when some changes were left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<CheckpointGap>,
}

/// Contents of a file at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileImage {
    pub content: Vec<u8>,
    pub mode: Option<u32>,
}

/// Files by path; `None` for a file that was not there.
pub type FileImages = BTreeMap<String, Option<FileImage>>;

/// What to keep before a change.
#[derive(Debug, Clone, Default)]
pub struct CheckpointCapture {
    pub paths: Vec<String>,
    pub label: String,
    pub tool: String,
    pub session_id: Option<String>,
    /// Contents already read; the others are read from disk.
    pub before: FileImages,
    /// Contents after the change when it is over; the checkpoint is then complete at once.
    pub after: Option<FileImages>,
    pub gap: Option<CheckpointGap>,
    pub command: Option<String>,
    pub started_at: Option<String>,
}

/// Which side of a checkpoint to bring back: `Before` undoes, `After` does it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckpointTarget {
    Before,
    After,
}

/// How far a restore may go.
#[derive(Debug, Clone, Default)]
pub struct RestoreOptions {
    /// Only a complete checkpoint of this session is used, as undo and redo need.
    pub expected_session_id: Option<String>,
    /// Overwrites files edited after the checkpoint.
    pub force: bool,
    /// Also brings back settings and secrets: `flecten.config.json`, `.flecten/`, `.env` files.
    pub include_protected: bool,
    /// Only these paths of the checkpoint.
    pub paths: Option<Vec<String>>,
}

str_enum!(
    /// `Conflict`: the file changed after the checkpoint. `Protected`: settings or secrets.
    /// `Blocked`: a link, a folder or an error stands in the way.
    RestoreSkipReason { Conflict = "conflict", Protected = "protected", Blocked = "blocked" }
);

/// A file a restore left alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreSkip {
    pub path: String,
    pub reason: RestoreSkipReason,
}

/// What a restore did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreResult {
    pub id: String,
    pub target: CheckpointTarget,
    pub restored: Vec<String>,
    pub removed: Vec<String>,
    pub unchanged: Vec<String>,
    pub skipped: Vec<RestoreSkip>,
}

str_enum!(CheckpointChange { Added = "added", Modified = "modified", Deleted = "deleted", Unchanged = "unchanged" });

/// How one file differs between the sides of a checkpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointDiffFile {
    pub path: String,
    pub status: CheckpointChange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_hash: Option<String>,
}

/// The changes of a checkpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointDiff {
    pub id: String,
    pub files: Vec<CheckpointDiffFile>,
}

/// The checkpoints of a workspace. Errors have a code of `checkpoint_codes`.
pub trait Checkpoints: Send + Sync {
    /// Keeps files before a change.
    fn capture(
        &self,
        capture: CheckpointCapture,
        signal: Abort,
    ) -> BoxFuture<'_, Result<Checkpoint>>;

    /// Completes a checkpoint with the files as they are now, or with `after` where it is given.
    fn record_after<'a>(
        &'a self,
        id: &'a str,
        after: Option<FileImages>,
        gap: Option<CheckpointGap>,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Checkpoint>>;

    /// Newest first.
    fn list(&self) -> BoxFuture<'_, Result<Vec<Checkpoint>>>;

    /// One checkpoint; an error when there is none with this id.
    fn find<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Checkpoint>> {
        Box::pin(async move {
            let found = self.list().await?.into_iter().find(|known| known.id == id);
            found.ok_or_else(|| fl_base::Error::invalid(format!("Unknown checkpoint: {id}")))
        })
    }

    /// The folder the files belong to, where the store knows it.
    fn workspace(&self) -> Option<&Path> {
        None
    }

    fn diff<'a>(&'a self, id: &'a str, signal: Abort) -> BoxFuture<'a, Result<CheckpointDiff>>;

    /// Brings files back and says which ones it left alone.
    fn restore<'a>(
        &'a self,
        id: &'a str,
        target: CheckpointTarget,
        options: RestoreOptions,
        signal: Abort,
    ) -> BoxFuture<'a, Result<RestoreResult>>;
}
