//! Errors a language server or a linter sees in files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Result};
use fl_proto::str_enum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

str_enum!(DiagnosticSeverity { Error = "error", Warning = "warning" });

/// One message about a file. Lines and columns count from 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticItem {
    pub file: String,
    pub line: u32,
    pub column: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<DiagnosticSeverity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub message: String,
}

/// Messages by file.
pub type DiagnosticSnapshot = BTreeMap<PathBuf, Vec<DiagnosticItem>>;

/// Diagnostics of the files a session changes.
pub trait FileDiagnostics: Send + Sync {
    /// The messages before a change, to tell old ones from new ones.
    fn before_write<'a>(
        &'a self,
        paths: &'a [PathBuf],
        signal: Abort,
    ) -> BoxFuture<'a, Result<DiagnosticSnapshot>>;

    /// The messages the change brought.
    fn after_write<'a>(
        &'a self,
        paths: &'a [PathBuf],
        before: DiagnosticSnapshot,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Vec<DiagnosticItem>>>;

    /// Takes messages that came in after their edit was over.
    fn drain_pending(&self) -> Vec<DiagnosticItem>;

    /// Whether a language server of this machine can check files of the workspace.
    fn has_language_server(&self) -> bool {
        true
    }

    /// Starts language servers in the background for these files; without paths it does nothing.
    fn warmup(&self, paths: &[PathBuf]);

    /// Messages of one file; `None` when nothing checks files of its kind.
    fn inspect_file<'a>(
        &'a self,
        file: &'a Path,
        include_warnings: bool,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Option<Vec<DiagnosticItem>>>>;

    /// Sends a request to the language server of a file. A null answer of the server is
    /// `Value::Null`; an error of code `not_found` means that no language server is available.
    fn query_lsp<'a>(
        &'a self,
        file: &'a Path,
        method: &'a str,
        params: JsonObject,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Value>>;

    /// Stops the servers and waits until they are gone.
    fn dispose(&self) -> BoxFuture<'static, ()>;
}

/// One file a tool wrote; `None` means that it was not there before the change, or is gone after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenFile {
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// What a tool that writes adds to its result: parse errors the change brought and the callers of
/// changed signatures. Empty when there is nothing to say.
pub trait PostWriteNotes: Send + Sync {
    /// `lsp_reported`: a language server already told of the change, so no parse check is needed.
    fn post_write_notes(
        &self,
        files: Vec<WrittenFile>,
        context: crate::ToolContext,
        lsp_reported: bool,
    ) -> BoxFuture<'static, String>;
}
