//! Records saved on the way of a page summary, with no request of their own.

use fl_base::{BoxFuture, Error, Result};
use fl_events::Message;
use fl_events::memory::MemoryReconciliation;
use fl_events::memory_command::MemoryCandidate;
use serde_json::Value;

use crate::runtime::MemoryRuntime;
use crate::sources::memory_sources;

const MAX_CANDIDATES: usize = 3;

/// Reads a list of at most three candidates.
pub(crate) fn parse_candidates(value: Value) -> Result<Vec<MemoryCandidate>> {
    let Value::Array(items) = value else {
        return Err(Error::invalid("Expected a list of memory candidates"));
    };
    if items.len() > MAX_CANDIDATES {
        return Err(Error::invalid(
            "Too big: expected at most 3 memory candidates",
        ));
    }
    items
        .into_iter()
        .map(|item| MemoryCandidate::parse(item).map_err(|issue| Error::invalid(issue.to_string())))
        .collect()
}

impl MemoryRuntime {
    /// What the summary request is told about saving.
    pub fn checkpoint_instructions(&self) -> String {
        fl_base::prompt!("memory-checkpoint.md").into_owned()
    }

    /// Saves the `memoryCandidates` of a summary. `originals` is the history before anything was
    /// cut for the summarizer: a cut copy of a message is not evidence.
    pub fn capture<'a>(
        &'a self,
        candidates: Value,
        messages: &'a [Message],
        originals: &'a [Message],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.captured(candidates, messages, originals))
    }

    async fn captured(
        &self,
        candidates: Value,
        messages: &[Message],
        originals: &[Message],
    ) -> Result<()> {
        if !self.may_write().await {
            return Err(Error::invalid(
                "Memory checkpoint is disabled by the current write policy.",
            ));
        }
        let candidates = parse_candidates(candidates)?;
        let whole: Vec<Message> = messages
            .iter()
            .filter(|message| originals.contains(message))
            .cloned()
            .collect();
        let sources = memory_sources(&whole, &self.options.session_id);
        if !candidates.is_empty() {
            let save = self.drafts(candidates, &sources)?;
            let change = MemoryReconciliation {
                save,
                forget: Vec::new(),
            };
            self.options.port.reconcile(change).await?;
        }
        Ok(())
    }

    /// Keeps the failure as a notice for the next turn.
    pub fn checkpoint_failed(&self, error: &Error) {
        self.set_notice(format!(
            "Memory checkpoint failed: {}\n\nThe conversation summary was preserved.",
            error.message
        ));
    }
}
