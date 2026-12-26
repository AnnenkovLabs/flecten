//! Who writes the summary: the model in its own context, the page writer, or nobody.

use std::sync::{Mutex, PoisonError};

use fl_base::{BoxFuture, Result};
use fl_context::{Summarize, SummarizeContext, page_state};
use fl_events::Message;
use fl_events::context_summary::{ContextSummary, SummaryFields};
use fl_memory::{
    Pointers, WrittenPage, continuation_page, deterministic_page, render_continuation,
};

use super::frame::Frame;
use crate::summary::warm_summary;

/// How the last summary came to be.
#[derive(Clone, Default)]
pub(super) struct Written {
    /// The page, when the writer made one.
    pub page: Option<WrittenPage>,
    /// The state of a summary made without the writer.
    pub summary: Option<ContextSummary>,
    /// The model was asked and gave nothing.
    pub fallback: bool,
}

pub(super) struct PageSummarizer<'a> {
    pub frame: &'a Frame<'a>,
    /// Size of the request before.
    pub before: u64,
    /// In the language of the model.
    pub focus: Option<String>,
    pub precomputed: Option<SummaryFields>,
    /// Asks the model in its own context first.
    pub warm: bool,
    pub written: Mutex<Written>,
}

impl PageSummarizer<'_> {
    pub fn written(&self) -> Written {
        let written = self.written.lock();
        written.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn wrote(&self, written: Written) {
        *self.written.lock().unwrap_or_else(PoisonError::into_inner) = written;
    }

    fn mechanical(
        &self,
        old: &[Message],
        context: &SummarizeContext<'_>,
        fields: Option<SummaryFields>,
        fallback: bool,
    ) -> Result<String> {
        let fields = fields.unwrap_or_else(|| deterministic_page(old));
        let pointers = Pointers::default();
        let summary = continuation_page(old, context, fields, None, &pointers)?;
        let text = render_continuation(&summary, &pointers);
        self.wrote(Written {
            page: None,
            summary: Some(summary),
            fallback,
        });
        Ok(text)
    }

    async fn write(&self, old: &[Message], context: SummarizeContext<'_>) -> Result<String> {
        let options = self.frame.options;
        self.frame.life.start(self.before);
        let full = context.archive_messages;
        let context = SummarizeContext {
            loaded_tools: Some(options.tools.loaded_tools()),
            active_page: page_state(full, &|_| false).active,
            ..context
        };
        let mut fields = self.precomputed.clone();
        let Some(writer) = &options.page_writer else {
            return self.mechanical(old, &context, fields, false);
        };
        let focus = self.focus.as_deref();
        if self.warm {
            let memory = writer.memory_checkpoint();
            fields = warm_summary(full, options, &context.signal, focus, memory.as_ref()).await?;
            // A second request without the cache would cost far more than this summary is worth.
            if fields.is_none() {
                return self.mechanical(old, &context, None, true);
            }
        }
        let text = writer.write(old, context, focus, fields).await?;
        let page = writer.last();
        self.wrote(Written {
            fallback: page.as_ref().is_some_and(|page| page.fallback),
            page,
            summary: None,
        });
        Ok(text)
    }
}

impl Summarize for PageSummarizer<'_> {
    fn summarize<'a>(
        &'a self,
        old_messages: &'a [Message],
        context: SummarizeContext<'a>,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(self.write(old_messages, context))
    }
}
