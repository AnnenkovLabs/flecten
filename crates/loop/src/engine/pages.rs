//! The logical pages of a Worker.

use fl_agent_context::{CompactionCause, run_in_context_compaction, run_in_context_rewind};
use fl_base::{Error, Result};
use fl_context::published_page_result;
use fl_events::event::MessageFinished;
use fl_events::page_command::PageReport;
use fl_events::{AssistantMessage, EventKind, ToolCall, ToolResult};
use fl_ports::DoneReport;

use super::Engine;
use crate::notices::notify;
use crate::retry::compact;

/// What the user gets when a page cannot be finished.
pub(super) fn blocked_report(page: &PageReport) -> String {
    let mut parts = vec![
        "# Logical page blocked".to_owned(),
        page.summary.clone(),
        "## Evidence".to_owned(),
    ];
    parts.extend(page.evidence.iter().map(|item| format!("- {item}")));
    parts.extend(["## Next step".to_owned(), page.next.clone()]);
    parts.join("\n\n")
}

impl Engine {
    /// Puts a summary in the place of a page that is finished or blocked. Whether there was one.
    pub(super) async fn checkpoint_page(&self) -> Result<bool> {
        let Some(pages) = self.pages.as_ref().filter(|pages| pages.pending()) else {
            return Ok(false);
        };
        let checkpoint = compact(&self.options, Some(CompactionCause::PageCheckpoint)).await?;
        if !checkpoint.compacted {
            let reason = checkpoint
                .reason
                .map_or("no checkpoint", |reason| reason.as_str());
            return Err(Error::internal(format!(
                "Logical page checkpoint failed: {reason}"
            )));
        }
        pages.checkpointed();
        Ok(true)
    }

    /// Carries out what the calls asked of the page. Whether a page ended.
    pub(super) async fn apply_page_calls(
        &self,
        calls: &[ToolCall],
        results: &[ToolResult],
    ) -> Result<bool> {
        let Some(pages) = &self.pages else {
            return Ok(false);
        };
        let (history, options) = (&self.options.history, &self.options);
        let has_changed = run_in_context_compaction(history, calls, results, options, pages)
            .await?
            || run_in_context_rewind(history, results, options, pages);
        if has_changed {
            return Ok(false);
        }
        self.checkpoint_page().await
    }

    /// The answer the model prepared with its last page.
    pub(super) fn prepared_result(&self) -> Option<String> {
        self.pages
            .as_ref()?
            .final_result()
            .filter(|text| !text.is_empty())
    }

    /// Publishes a prepared answer, without asking the model for it again.
    pub(super) fn publish(&mut self, text: Option<String>) -> Option<DoneReport> {
        let text = text?;
        let remaining = self.goal.remaining();
        let issue = self.guard().or_else(|| {
            let is_open = !remaining.is_empty();
            is_open.then(|| {
                format!(
                    "Cannot finish while work remains:\n{}",
                    remaining.join("\n")
                )
            })
        });
        if let Some(issue) = issue {
            notify(&self.options, &issue);
            return None;
        }
        let done = DoneReport {
            summary: text.clone(),
            evidence: Vec::new(),
        };
        self.options.history.push(
            AssistantMessage {
                content: published_page_result(&text),
                ..AssistantMessage::default()
            }
            .into(),
        );
        self.goal.mark_done(&done);
        self.emit(EventKind::MessageStarted);
        self.emit(EventKind::MessageFinished(Box::new(MessageFinished {
            summary: Some(text.clone()),
            text: text.clone(),
            complete: Some(true),
            ..MessageFinished::default()
        })));
        self.last_text = text;
        Some(done)
    }

    /// Why the work is not done although the model says so.
    pub(super) fn guard(&self) -> Option<String> {
        self.options.completion_guard.as_ref()?()
    }
}
