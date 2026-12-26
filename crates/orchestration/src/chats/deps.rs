//! What led chats work with.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_events::ToolResult;
use fl_exec::sandbox::{SandboxManager, SandboxManagerOptions};
use fl_ports::{ChatNames, DaemonLink, ModelSelection, SessionLogs, SessionPool};

use super::cap::LedCaps;
use super::code::CodeTravel;
use crate::ReadConfig;

/// Told of a folder whose files changed.
pub type FilesChanged = Arc<dyn Fn(&Path) + Send + Sync>;

/// What led chats of a project need from the app.
pub struct ChatDeps {
    pub cwd: PathBuf,
    pub config: ReadConfig,
    pub pool: Arc<dyn SessionPool>,
    pub logs: Arc<dyn SessionLogs>,
    pub models: Arc<dyn ModelSelection>,
    pub names: Arc<dyn ChatNames>,
    /// Whether the user trusts the project.
    pub trusted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Told that files of the project changed. Only a project has it: a chat without one never
    /// carries its folder to another computer.
    pub git_changed: Option<FilesChanged>,
    pub caps: Arc<LedCaps>,
    pub code: Arc<dyn CodeTravel>,
    /// The daemon of this profile; absent in a runtime without a profile folder.
    pub daemon: Option<Arc<dyn DaemonLink>>,
}

impl ChatDeps {
    /// The sandboxes of the project, made where the settings say.
    pub(crate) fn sandboxes(&self) -> SandboxManager {
        let config = (self.config)();
        let root = config
            .sandboxes
            .as_ref()
            .and_then(|sandboxes| sandboxes.root.as_ref());
        SandboxManager::new(SandboxManagerOptions {
            project: self.cwd.clone(),
            root: root.map(PathBuf::from),
            ports: None,
            trusted: Some(Arc::clone(&self.trusted)),
        })
    }

    pub(crate) fn files_changed(&self) {
        if let Some(changed) = &self.git_changed {
            changed(&self.cwd);
        }
    }
}

/// A result of the `chats` tool that failed.
pub(crate) fn fail(error: impl Into<String>) -> ToolResult {
    ToolResult {
        error: Some(error.into()),
        ..ToolResult::default()
    }
}
