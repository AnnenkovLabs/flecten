//! What an action needs from the outside.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_ports::PullCreated;
use fl_proto_services::git::GitStep;

use super::Generate;

/// The pull request an action wants opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPullInput {
    pub cwd: PathBuf,
    pub base: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
}

/// Opens a pull request, or finds the open one of the branch.
pub type OpenPull =
    Arc<dyn Fn(OpenPullInput) -> BoxFuture<'static, Result<PullCreated>> + Send + Sync>;
/// Hears which step runs and what git or a hook printed last.
pub type Progress = Arc<dyn Fn(GitStep, Option<String>) + Send + Sync>;

/// The worktree of a chat that has its own.
#[derive(Clone)]
pub struct SandboxBranch {
    pub id: String,
    /// Records the new name of its branch.
    pub rename: Arc<dyn Fn(String) -> BoxFuture<'static, Result<()>> + Send + Sync>,
}

/// What an action needs from the outside.
#[derive(Clone)]
pub struct ActionDeps {
    pub cwd: PathBuf,
    pub signal: Abort,
    pub progress: Progress,
    pub generate: Generate,
    pub open_pull: OpenPull,
    pub sandbox: Option<SandboxBranch>,
}
