//! Short texts of the small-tasks model, and the names of chats.

use fl_base::{Abort, BoxFuture, Result};
use fl_events::storage::SessionSummary;

/// Writes short texts, such as commit messages and descriptions of pull requests.
pub trait TextGenerator: Send + Sync {
    /// One answer to one message. `session_id` is the chat that pays for it.
    fn generate(
        &self,
        system: &str,
        content: &str,
        session_id: Option<&str>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<String>>;
}

/// Renames chats for the user.
pub trait ChatNames: Send + Sync {
    /// Sets a title that the model does not replace.
    fn rename(&self, session_id: &str, title: &str) -> BoxFuture<'static, Result<SessionSummary>>;
}
