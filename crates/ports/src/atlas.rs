//! The documents and boards of Atlas.

use std::path::PathBuf;

use fl_base::{Abort, BoxFuture, Result};
use serde_json::Value;

/// Atlas as a chat uses it.
pub trait AtlasAccess: Send + Sync {
    /// Runs the checked arguments of the `atlas` tool and gives the text for the model. `session_id`
    /// is the chat that proposals and cards name.
    fn execute(
        &self,
        args: Value,
        session_id: &str,
        signal: Abort,
    ) -> BoxFuture<'static, Result<String>>;

    /// Files behind the `[[links]]` of a message.
    fn mentions(&self, prompt: &str, signal: Abort) -> BoxFuture<'static, Result<Vec<PathBuf>>>;
}
