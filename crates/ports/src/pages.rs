//! Pages: the summaries that take the place of old conversation, with the full text behind them.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::page_command::{PageRead, PageSearch};
use fl_events::{ToolCall, ToolResult};
use serde_json::Value;

/// Whether the session may read a file of the archive.
pub type PageAccess = Arc<dyn Fn(PathBuf) -> BoxFuture<'static, bool> + Send + Sync>;

/// The saved pages and transcripts of a session. Failures are in the results.
pub trait PageArchive: Send + Sync {
    fn list(&self, access: Option<PageAccess>) -> BoxFuture<'_, ToolResult>;

    fn read(&self, input: PageRead, access: Option<PageAccess>) -> BoxFuture<'_, ToolResult>;

    fn search(&self, input: PageSearch, access: Option<PageAccess>) -> BoxFuture<'_, ToolResult>;
}

/// Where compaction writes its pages.
pub trait PageSink: Send + Sync {
    /// Writes `pages/<page>.md` with its transcript and gives the path; `None` when the session has
    /// no folder.
    fn write(
        &self,
        page: u32,
        markdown: String,
        transcript: Option<String>,
        signal: Abort,
    ) -> BoxFuture<'_, Result<Option<PathBuf>>>;

    /// Pages already on disk, so that numbers go on after a restart.
    fn count(&self) -> BoxFuture<'_, Result<u32>>;

    /// Folder of the full tool outputs a page may point to.
    fn logs_dir(&self) -> Option<PathBuf>;

    fn archive(&self) -> Option<Arc<dyn PageArchive>>;
}

/// The pages of a running conversation, as the `context` tool works on them.
pub trait ContextPages: Send + Sync {
    /// Runs the `context` tool. Failures are in the result.
    fn execute(&self, args: Value, access: PageAccess) -> BoxFuture<'_, ToolResult>;

    /// Why these calls have to wait while a page is open; `None` lets them run.
    fn guard(&self, calls: &[ToolCall]) -> Option<String>;
}
