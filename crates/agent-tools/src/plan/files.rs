//! Where plans are kept: `.flecten/plans/` in the folder the chat works in.

use std::path::Path;

use fl_base::redact::redact;
use fl_base::{Abort, Error, Result};

/// The one plan being written in this chat.
pub(super) fn draft_path(chat: &str) -> String {
    format!(".flecten/plans/{chat}.md")
}

/// The version the user last commented on.
pub(super) fn reviewed_path(chat: &str) -> String {
    format!(".flecten/plans/{chat}.reviewed.md")
}

/// An approved plan stays as its own file.
pub(super) fn approved_path(chat: &str) -> String {
    let now = fl_base::time::now_iso().replace(':', "-");
    format!(".flecten/plans/{chat}-{now}.md")
}

pub(super) async fn read(cwd: &Path, path: &str) -> Result<Option<String>> {
    let file = cwd.join(path);
    match tokio::fs::read(&file).await {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::file("read", &file, error)),
    }
}

pub(super) async fn write(cwd: &Path, path: &str, markdown: &str, signal: &Abort) -> Result<()> {
    let text = format!(
        "{}\n",
        redact(markdown).trim_end_matches(fl_base::strings::is_space)
    );
    fl_base::fs::write_atomic(&cwd.join(path), text.into_bytes(), None, signal).await
}
