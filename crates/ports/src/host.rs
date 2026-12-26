//! What single features need from the app around them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;

use crate::OnDrop;

/// A change of the settings. It runs at the moment of saving and gets the settings of then, so two
/// changes at once are both kept. Do slow work before, and touch only the fields it is about.
pub type ConfigChange = Box<dyn FnOnce(&HarnessConfig) -> Result<HarnessConfig> + Send>;

/// The settings of a workspace, for features that change them.
pub trait ConfigHost: Send + Sync {
    /// Folder of the workspace.
    fn cwd(&self) -> PathBuf;

    fn config(&self) -> Arc<HarnessConfig>;

    /// Writes the settings, reads them back and applies them to the running app, one change after
    /// the other. A change that changes nothing writes nothing. `clear_secrets` are names of saved
    /// keys to delete with it.
    fn commit(
        &self,
        change: ConfigChange,
        clear_secrets: Vec<String>,
    ) -> BoxFuture<'static, Result<()>>;
}

/// The chats of a workspace, for moving one to another computer.
pub trait MoveHost: Send + Sync {
    /// Folder of the workspace.
    fn cwd(&self) -> PathBuf;

    /// Whether the user trusts the folder, so that its sandbox setup may run.
    fn trusted(&self) -> bool;

    /// Whether this is the home of Lines, whose chats never move.
    fn is_lines_home(&self) -> bool;

    /// Whether the chat has a run, approval, question, subagent or background command.
    fn is_working(&self, session_id: &str) -> bool;

    /// Writes down everything of an idle chat and closes it.
    fn release(&self, session_id: &str) -> BoxFuture<'static, Result<()>>;

    /// Removes a chat the way the user deletes one.
    fn delete_session(&self, session_id: &str) -> BoxFuture<'static, Result<()>>;

    /// `host/owner/name` of the origin of the repository in `folder`, lowercase.
    fn repository_of(&self, folder: PathBuf) -> BoxFuture<'static, Option<String>>;
}

/// Keeps the computer from falling asleep.
pub trait Awake: Send + Sync {
    /// Holds it awake for a time or until the handle is dropped. `None` when the system offers no
    /// way to or refused.
    fn hold(&self, duration: Duration) -> BoxFuture<'static, Option<OnDrop>>;
}
