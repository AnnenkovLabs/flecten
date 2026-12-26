//! The edges of Lines: its GitHub side and its chats.

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_proto::task_progress::TaskProgress;
use fl_proto_services::lines::LinesGitHubState;

use crate::{SessionHandle, SessionOptions, TimedEvent, Tool};

/// GitHub as the runtime of Lines uses it.
pub trait GitHubChannel: Send + Sync {
    /// Reads what was saved, before the lines load.
    fn init(&self) -> BoxFuture<'static, Result<()>>;

    /// Starts to look for news.
    fn start(&self);

    fn stop(&self);

    fn state(&self) -> BoxFuture<'static, Result<LinesGitHubState>>;

    /// Takes a webhook delivery whose signature is already checked. Each id counts once.
    fn deliver(&self, id: &str, event: &str, body: &str) -> BoxFuture<'static, Result<()>>;

    /// Ties a task to the issue or pull request its line works on now, so that GitHub shows its
    /// progress.
    fn bind(
        &self,
        line_id: &str,
        project: &str,
        session_id: &str,
    ) -> BoxFuture<'static, Result<()>>;

    /// Shows the progress of a task.
    fn update_progress(
        &self,
        project: &str,
        session_id: &str,
        progress: TaskProgress,
    ) -> BoxFuture<'static, Result<()>>;

    /// Follows a task that goes on in another chat.
    fn move_progress(&self, project: &str, from: &str, to: &str);

    /// The `github` tool of a line; `read_only` for background work.
    fn tool(&self, line_id: &str, read_only: bool) -> Arc<dyn Tool>;
}

/// The chats of the lines, for restoring a session in the home of Lines.
pub trait LineSessions: Send + Sync {
    /// Session of the line that owns the id, or of the first line without one. Fails for a session
    /// that belongs to no line.
    fn session_of(&self, session_id: Option<&str>) -> Result<String>;

    /// Opens the chat of a line. `options` are those of an ordinary chat; the line changes model,
    /// prompt and tools.
    fn open(
        &self,
        session_id: &str,
        options: SessionOptions,
        events: Vec<TimedEvent>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>>;
}
