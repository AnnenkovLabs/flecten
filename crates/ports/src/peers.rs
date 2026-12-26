//! Chats that work side by side in one folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::{Abort, BoxFuture};
use fl_events::ToolResult;
use fl_events::context_reference::ContextReference;

/// Whether the asking chat may read a path.
pub type Readable = Arc<dyn Fn(PathBuf) -> BoxFuture<'static, bool> + Send + Sync>;

/// Which changes to look up.
#[derive(Clone)]
pub struct HistoryQuery {
    /// Relative to `folder`, with forward slashes; empty is all of it.
    pub path: String,
    /// The folder the asking chat works in.
    pub folder: PathBuf,
    /// First line, for the history of a range; with `end_line`.
    pub line: Option<u32>,
    pub end_line: Option<u32>,
    pub limit: usize,
    pub show_changes: bool,
    pub readable: Readable,
    pub signal: Abort,
}

/// What a chat knows of the other chats of its project. `chat` is the one that asks.
pub trait Peers: Send + Sync {
    /// Folder of the project.
    fn project(&self) -> &Path;

    /// Which chat changed what and why.
    fn history(&self, chat: &str, query: HistoryQuery) -> BoxFuture<'static, ToolResult>;

    /// The chats that work now, with their tasks and files.
    fn list(&self, chat: &str, signal: Abort) -> BoxFuture<'static, ToolResult>;

    /// Sends a message to another chat.
    fn send(&self, chat: &str, to: &str, message: &str) -> BoxFuture<'static, ToolResult>;

    /// The contexts of a message of the user with a note on the other chats, when there is news.
    /// It never fails and hardly waits. `chat` is absent for a new one.
    fn alongside(
        &self,
        chat: Option<&str>,
        contexts: Vec<ContextReference>,
    ) -> BoxFuture<'static, Vec<ContextReference>>;
}
