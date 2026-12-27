//! The open project as the window works on it: its files, search and replace, source control,
//! SQLite databases, terminal tabs, and the pull requests of its chats.

mod drafts;
mod edit;
mod files;
mod git_service;
mod ignore;
mod index;
mod listeners;
mod preview;
mod pull_context;
mod pull_links;
mod pull_service;
mod pull_watch;
mod replace;
mod search;
mod source_control;
mod sqlite;
mod terminal;

pub use drafts::{Draft, keep_draft, list_drafts};
pub use edit::save_project_file;
pub use files::change_workspace_file;
pub use git_service::{GitService, GitServiceOptions, git_runtime, has_remote};
pub use ignore::{
    BINARY_EXTENSIONS, IGNORED_DIRECTORIES, SEARCH_IGNORED_FILES, is_binary_extension,
    is_excluded_from_search, is_ignored_path,
};
pub use index::{WorkspaceFileIndex, list_workspace_files};
pub use preview::{FilePreview, PREVIEW_BYTES, preview_file};
pub use pull_context::{PullRequestParts, pull_request_context, pull_request_parts};
pub use pull_links::{LinkEdit, PullLinkStore, StoredLink, pull_key};
pub use pull_service::{PullService, PullServiceOptions};
pub use pull_watch::{Busy, PullWatch, PullWatchOptions, StartRun, SuppressEnd};
pub use replace::replace_workspace;
pub use search::{SearchResult, WorkspaceMatch, search_workspace};
pub use source_control::workspace_git;
pub use sqlite::inspect_sqlite_file;
pub use terminal::IdeTerminal;

use std::path::{Path, PathBuf};

use fl_base::{Error, Result};

/// Runs file work off the async threads.
fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> fl_base::BoxFuture<'static, Result<T>> {
    let task = tokio::task::spawn_blocking(work);
    Box::pin(async move {
        task.await
            .unwrap_or_else(|_| Err(Error::internal("A file task ended early.")))
    })
}

/// Checks a `files.*` command against its shape.
fn command<T: serde::de::DeserializeOwned>(input: serde_json::Value, what: &str) -> Result<T> {
    fl_base::json::read(input).map_err(|error| Error::invalid(format!("Invalid {what}: {error}")))
}

fn check_path(path: &str) -> Result<()> {
    if path.is_empty() || fl_base::utf16::len(path) > 4096 || path.contains('\0') {
        return Err(Error::invalid("Invalid file path"));
    }
    Ok(())
}

/// The real project folder and the real path of a file in it, or why it cannot be shown.
fn resolve_in_project(cwd: &Path, path: &str) -> Result<(PathBuf, PathBuf)> {
    let root = fl_base::paths::canonical_existing_path(cwd)?;
    let wanted = fl_base::paths::resolve_from(&root, Path::new(path));
    let target = fl_base::paths::real_path(&wanted)
        .map_err(|_| Error::new(fl_base::codes::NOT_FOUND, format!("file not found: {path}")))?;
    if !target.starts_with(&root) {
        return Err(Error::invalid(format!(
            "file is outside the project: {path}"
        )));
    }
    Ok((root, target))
}

/// Windows and macOS keep files whose names differ only in case apart no more than the person does.
fn comparable_name(name: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(any(windows, target_os = "macos")) {
        name.to_lowercase().into()
    } else {
        name.into()
    }
}

/// Folders the window reads but never writes.
const INTERNAL_FOLDERS: [&str; 4] = [".git", ".flecten", ".liquid", ".flecten-migration"];
