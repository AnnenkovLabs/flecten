//! Keeps secrets and personal data out of what a provider sees.

use std::sync::Arc;

use fl_base::Result;
use fl_events::ToolResult;
use fl_events::provider::ModelRequest;
use serde_json::Value;

use crate::ModelStream;

/// Secrets by the tags that stand for them. The same secret always has the same tag.
pub trait SecretVault: Send + Sync {
    /// Puts secrets in without looking for them, such as the key of the provider.
    fn seed(&self, values: &[String]);

    /// The secrets found so far, for cleaning logs.
    fn values(&self) -> Vec<String>;

    /// Whether the text has a secret the vault knows.
    fn contains(&self, text: &str) -> bool;

    /// Finds secrets and puts tags in their place.
    fn protect_text(&self, text: &str) -> String;

    /// `protect_text` for every string of a value.
    fn protect(&self, value: Value) -> Value;

    /// `protect_text` for every string of a result, its data included.
    fn protect_result(&self, result: ToolResult) -> ToolResult;

    /// Puts secrets back in place of their tags. A value with a tag of somebody else stays as it is.
    fn restore(&self, value: Value) -> Value;

    /// `restore` that fails on a tag the vault does not know or that was cut off.
    fn try_restore(&self, value: Value) -> Result<Value>;
}

/// Puts tags in a text before anyone sees it.
pub type ProtectText = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// Which pipe of a process a text came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OutputChannel {
    Stdout,
    Stderr,
}

/// Stands in place of an output that is too long to be checked as a whole.
pub const PROTECTED_OUTPUT_TRUNCATED: &str =
    "[Provider protection: output exceeded the 2 MiB inspection limit and was suppressed.]\n";

/// Collects the output of a command until it can be checked as a whole: a secret may be split
/// between two pieces, or show first in the other pipe.
pub trait OutputGuard: Send {
    /// Takes a piece. Past 2 MiB everything is dropped.
    fn push(&mut self, text: &str, channel: OutputChannel);

    /// The protected output without control sequences, or the note that it was too long. Empty the
    /// second time.
    fn finish(&mut self) -> String;
}

/// Protection of one provider: tags go out, secrets come back only into tool calls.
pub trait ProviderProtection: Send + Sync {
    fn vault(&self) -> &Arc<dyn SecretVault>;

    /// The request with tags in place of secrets and the note about them in the system prompt.
    fn request(&self, request: ModelRequest) -> ModelRequest;

    /// A guard for the output of one command.
    fn output_guard(&self) -> Box<dyn OutputGuard>;

    /// Checks what the model answers; `request` is the protected request.
    fn events(&self, stream: ModelStream, request: &ModelRequest) -> ModelStream;

    /// `try_restore_arguments` that keeps the tags where it fails. Only for showing a call.
    fn restore_arguments(&self, tool: &str, args: Value) -> Value;

    /// The arguments a tool runs with; `tool` is its canonical name. A tool that hands text on
    /// keeps the tags, a file tool gets the secrets, and any other tool gets only secrets that are
    /// safe inside a shell word. On an error the call must be refused.
    fn try_restore_arguments(&self, tool: &str, args: Value) -> Result<Value>;
}
