//! Writes the page at a compaction boundary. The model writes the five fields; the page built
//! from records takes their place when it cannot, and after three failures it is not asked.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{BoxFuture, Result};
use fl_context::SummarizeContext;
use fl_events::context_summary::{ContextSummary, SummaryFields};
use fl_events::event::{CompactionSource, SummaryStage};
use fl_events::provider::response_of_error;
use fl_events::{EventKind, LoopEvent, Message};
use fl_ports::{ModelProvider, PageArchive, PageSink};
use fl_proto::reasoning_effort::ReasoningEffort;

use super::archive::archive_transcript;
use super::continuation::{continuation_page, render_continuation};
use super::deterministic::{deterministic_page, original_request};
use super::render::{Pointers, render_page};
use super::report::completed_page_report;
use crate::runtime::MemoryRuntime;

const MAX_SUMMARY_TOKENS: u64 = 4000;
const MODEL_FAILURE_LIMIT: u32 = 3;

/// Keeps plain summaries small and leaves room for reasoning, which shares the output limit.
pub fn summary_output_tokens(
    max_output_tokens: u64,
    reasoning: Option<ReasoningEffort>,
    available_window: Option<u64>,
) -> u64 {
    let headroom = reasoning.map_or(0, |effort| match effort {
        ReasoningEffort::None => 0,
        ReasoningEffort::Minimal => 1_024,
        ReasoningEffort::Low => 2_048,
        ReasoningEffort::Medium => 8_192,
        ReasoningEffort::High => 16_384,
        ReasoningEffort::Xhigh => 24_576,
        ReasoningEffort::Max => 32_768,
    });
    let bounded = (MAX_SUMMARY_TOKENS + headroom).min(max_output_tokens);
    available_window
        .map_or(bounded, |window| bounded.min(window.max(512)))
        .max(512)
}

/// What the writer works with; the session renews it before each use.
#[derive(Clone)]
pub struct PageWriterOptions {
    pub provider: Arc<dyn ModelProvider>,
    pub max_output_tokens: u64,
    pub context_window: u64,
    pub reasoning: Option<ReasoningEffort>,
    pub sink: Option<Arc<dyn PageSink>>,
    pub memory_checkpoint: Option<MemoryRuntime>,
    pub on_event: Option<Arc<dyn Fn(LoopEvent) + Send + Sync>>,
}

impl PageWriterOptions {
    pub(crate) fn emit(&self, event: EventKind) {
        if let Some(listener) = &self.on_event {
            listener(event);
        }
    }

    fn summary_failed(&self, stage: SummaryStage, reason: impl Into<String>) {
        self.emit(EventKind::ContextSummaryFailed {
            stage,
            reason: reason.into(),
        });
    }
}

/// The page that was written last.
#[derive(Debug, Clone, PartialEq)]
pub struct WrittenPage {
    pub page: u64,
    pub source: CompactionSource,
    pub path: Option<PathBuf>,
    pub markdown: String,
    pub context_summary: ContextSummary,
    /// The model was asked and gave nothing, so this page is mechanical.
    pub fallback: bool,
}

#[derive(Default)]
struct State {
    pages: u64,
    failures: u32,
    last: Option<WrittenPage>,
}

/// Writes the pages of one session.
pub struct PageWriter {
    options: Mutex<PageWriterOptions>,
    state: Mutex<State>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl PageWriter {
    /// `existing_pages` is what the sink counted, so that numbers go on after a restart.
    pub fn new(options: PageWriterOptions, existing_pages: u32) -> Self {
        Self {
            options: Mutex::new(options),
            state: Mutex::new(State {
                pages: existing_pages.into(),
                ..State::default()
            }),
        }
    }

    pub fn set_options(&self, options: PageWriterOptions) {
        *lock(&self.options) = options;
    }

    pub fn pages(&self) -> u64 {
        lock(&self.state).pages
    }

    pub fn last(&self) -> Option<WrittenPage> {
        lock(&self.state).last.clone()
    }

    pub fn memory_checkpoint(&self) -> Option<MemoryRuntime> {
        lock(&self.options).memory_checkpoint.clone()
    }

    pub fn archive(&self) -> Option<Arc<dyn PageArchive>> {
        lock(&self.options).sink.as_ref()?.archive()
    }

    /// Replaces `messages` with a page and returns its continuation message. `precomputed` is a
    /// summary the model already wrote in its own context.
    pub fn write<'a>(
        &'a self,
        messages: &'a [Message],
        context: SummarizeContext<'a>,
        focus: Option<&'a str>,
        precomputed: Option<SummaryFields>,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(self.compose(messages, context, focus, precomputed))
    }

    async fn compose(
        &self,
        messages: &[Message],
        context: SummarizeContext<'_>,
        focus: Option<&str>,
        precomputed: Option<SummaryFields>,
    ) -> Result<String> {
        context.signal.check()?;
        let options = lock(&self.options).clone();
        let completed = precomputed.is_none() && completed_page_report(messages).is_some();
        let given = precomputed.is_some();
        let mut source = if given {
            CompactionSource::Model
        } else {
            CompactionSource::Deterministic
        };
        let mut summary = precomputed;
        if !given && !completed && lock(&self.state).failures < MODEL_FAILURE_LIMIT {
            summary = self.ask(&options, messages, &context, focus).await;
            if summary.is_some() {
                source = CompactionSource::Model;
            }
        }
        context.signal.check()?;
        let page = lock(&self.state).pages + 1;
        let fields = summary.unwrap_or_else(|| deterministic_page(messages));
        let markdown = render_page(page, &fields, original_request(messages));
        let full = if context.archive_messages.is_empty() {
            messages
        } else {
            context.archive_messages
        };
        let number = u32::try_from(page).unwrap_or(u32::MAX);
        let (path, logs_dir) = match &options.sink {
            Some(sink) => {
                let transcript = Some(archive_transcript(number, full));
                let signal = context.signal.clone();
                let path = sink
                    .write(number, markdown.clone(), transcript, signal)
                    .await?;
                (path, sink.logs_dir())
            }
            None => (None, None),
        };
        context.signal.check()?;
        // Fitted only now that the path is known; the page on disk keeps the richer summary.
        let pointers = Pointers { path, logs_dir };
        let context_summary = continuation_page(messages, &context, fields, Some(page), &pointers)?;
        let text = render_continuation(&context_summary, &pointers);
        let mut state = lock(&self.state);
        state.pages = page;
        state.last = Some(WrittenPage {
            page,
            source,
            path: pointers.path,
            markdown,
            context_summary,
            fallback: !given && !completed && source == CompactionSource::Deterministic,
        });
        Ok(text)
    }

    /// Asks the model, and counts and reports what it could not do.
    async fn ask(
        &self,
        options: &PageWriterOptions,
        messages: &[Message],
        context: &SummarizeContext<'_>,
        focus: Option<&str>,
    ) -> Option<SummaryFields> {
        let answer = super::request::model_summary(options, messages, context, focus).await;
        if context.signal.is_aborted() {
            return None;
        }
        let failures = {
            let mut state = lock(&self.state);
            state.failures = if matches!(answer, Ok(Ok(_))) {
                0
            } else {
                state.failures + 1
            };
            state.failures
        };
        let summary = match answer {
            Ok(Ok(summary)) => return Some(summary),
            Ok(Err(reason)) => {
                options.summary_failed(SummaryStage::Schema, reason);
                None
            }
            Err(error) => {
                let reason = response_of_error(&error).map_or_else(
                    || error.code.as_str().to_owned(),
                    |response| response.outcome,
                );
                options.summary_failed(SummaryStage::Provider, reason);
                None
            }
        };
        if failures == MODEL_FAILURE_LIMIT {
            options.summary_failed(SummaryStage::Disabled, "summary_failure_limit_reached");
        }
        summary
    }
}
