//! The pages of a chat, a compaction the user asked for, and how full the context is.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use fl_agent_context::{
    ChatHistory, CompactionRequest, compactable, context_estimate, deep_keep_tokens,
    effective_working_set_limit,
};
use fl_base::hash::uuid;
use fl_base::{Abort, BoxFuture, Result};
use fl_context::CompactionState;
use fl_events::event::UsageSource;
use fl_events::{EventKind, LoopEvent};
use fl_memory::{MemoryRuntime, PageWriter, PageWriterOptions};
use fl_ports::{EventSink, PageSink, SessionOptions};
use fl_proto::compaction::{
    CompactionProgress, CompactionReason, CompactionStatus, CompactionTrigger,
};
use futures_util::future::Shared;
use serde::Serialize;

use crate::active_run::stopped;
use crate::runtime::lock;

/// How full the context of a session is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct ContextReading {
    pub used: u64,
    pub window: u64,
    pub reserve: u64,
    pub source: UsageSource,
}

/// What came of a compaction between runs.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct IdleOutcome {
    pub compacted: bool,
    pub reason: Option<CompactionReason>,
}

/// Ends with the compaction, for everybody who waits for it.
pub(crate) type IdleEnd = Shared<BoxFuture<'static, IdleOutcome>>;

/// Holds one request at a time. During a run it goes to the next step of the model, after it to a
/// compaction of its own.
#[derive(Default)]
pub(crate) struct SessionCompaction {
    /// Stops automatic compaction after failures in a row.
    pub breaker: Arc<Mutex<CompactionState>>,
    state: Mutex<State>,
}

/// The pages of one session and where they go.
#[derive(Clone)]
struct Pages {
    writer: Arc<PageWriter>,
    sink: Option<Arc<dyn PageSink>>,
}

#[derive(Default)]
struct State {
    pages: HashMap<String, Pages>,
    request: Option<(CompactionRequest, EventSink)>,
    reading: Option<(String, ContextReading)>,
    idle: Option<(Abort, IdleEnd)>,
}

pub(crate) fn compaction_id() -> String {
    format!("c_{}", uuid())
}

/// A state of a compaction the user asked for.
pub(crate) fn manual(id: &str, status: CompactionStatus) -> CompactionProgress {
    CompactionProgress {
        id: id.to_owned(),
        status,
        trigger: CompactionTrigger::Manual,
        before: None,
        focus: None,
        reason: None,
        detail: None,
    }
}

impl SessionCompaction {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// The pages of a session, set up for what comes next.
    pub async fn writer(
        &self,
        session_id: &str,
        options: &SessionOptions,
        memory_checkpoint: Option<MemoryRuntime>,
        on_event: EventSink,
    ) -> Result<Arc<PageWriter>> {
        let known = self.state().pages.get(session_id).cloned();
        let sink = match &known {
            Some(pages) => pages.sink.clone(),
            None => options.pages.as_ref().map(|pages| pages(session_id, None)),
        };
        let settings = PageWriterOptions {
            provider: options.provider.clone(),
            max_output_tokens: options.max_output_tokens,
            context_window: options.context.window,
            reasoning: None,
            sink: sink.clone(),
            memory_checkpoint,
            on_event: Some(on_event),
        };
        if let Some(pages) = known {
            pages.writer.set_options(settings);
            return Ok(pages.writer);
        }
        let existing = match &sink {
            Some(sink) => sink.count().await?,
            None => 0,
        };
        let writer = Arc::new(PageWriter::new(settings, existing));
        let pages = Pages {
            writer: writer.clone(),
            sink,
        };
        self.state().pages.insert(session_id.to_owned(), pages);
        Ok(writer)
    }

    /// Whether a summary is being written while no run is active.
    pub fn running(&self) -> bool {
        self.state().idle.is_some()
    }

    /// Asking again while a request waits changes nothing.
    pub fn schedule(&self, focus: Option<String>, emit: EventSink) {
        let id = compaction_id();
        {
            let mut state = self.state();
            if state.request.is_some() {
                return;
            }
            let request = CompactionRequest {
                id: Some(id.clone()),
                trigger: Some(CompactionTrigger::Manual),
                focus: focus.clone(),
                ..CompactionRequest::default()
            };
            state.request = Some((request, emit.clone()));
        }
        emit(EventKind::ContextCompaction(CompactionProgress {
            focus,
            ..manual(&id, CompactionStatus::Scheduled)
        }));
    }

    pub fn take(&self) -> Option<CompactionRequest> {
        let (request, _) = self.state().request.take()?;
        Some(request)
    }

    /// Drops the request that waits and stops a compaction between runs.
    pub fn cancel(&self) -> bool {
        let (request, idle) = {
            let mut state = self.state();
            let idle = state
                .idle
                .as_ref()
                .map(|(controller, _)| controller.clone());
            (state.request.take(), idle)
        };
        let any = request.is_some() || idle.is_some();
        if let Some((request, emit)) = request {
            emit(EventKind::ContextCompaction(CompactionProgress {
                reason: Some(CompactionReason::Aborted),
                ..manual(
                    request.id.as_deref().unwrap_or_default(),
                    CompactionStatus::Cancelled,
                )
            }));
        }
        if let Some(controller) = idle {
            controller.abort(stopped());
        }
        any
    }

    /// Marks a compaction between runs as started.
    pub fn begin_idle(&self, controller: Abort, end: IdleEnd) {
        self.state().idle = Some((controller, end));
    }

    pub fn end_idle(&self) {
        self.state().idle = None;
    }

    /// The end of the compaction in progress.
    pub fn idle_end(&self) -> Option<IdleEnd> {
        self.state().idle.as_ref().map(|(_, end)| end.clone())
    }

    /// Waits for a compaction between runs, so that a run never sees half of a replaced history.
    pub fn settled(&self) -> BoxFuture<'static, ()> {
        let end = self.idle_end();
        Box::pin(async move {
            if let Some(end) = end {
                end.await;
            }
        })
    }

    /// Keeps what the last request filled.
    pub fn note(&self, session_id: &str, event: &LoopEvent) {
        if let EventKind::ContextUsage {
            used,
            window,
            reserve,
            source,
            ..
        } = event
        {
            let reading = ContextReading {
                used: *used,
                window: *window,
                reserve: *reserve,
                source: *source,
            };
            self.state().reading = Some((session_id.to_owned(), reading));
        }
    }

    /// The last measure, or an estimate for a chat that sent nothing yet.
    pub fn reading(
        &self,
        options: &SessionOptions,
        session_id: Option<&str>,
        history: &ChatHistory,
    ) -> Option<ContextReading> {
        let session_id = session_id?;
        let (window, reserve) = (options.context.window, options.context.reserve);
        let last = self.state().reading.clone();
        if let Some((_, reading)) = last.filter(|(owner, _)| owner == session_id) {
            return Some(ContextReading {
                window,
                reserve,
                ..reading
            });
        }
        (!history.is_empty()).then(|| ContextReading {
            used: estimate(options, history),
            window,
            reserve,
            source: UsageSource::Estimate,
        })
    }
}

/// The size of the next request, estimated.
pub(crate) fn estimate(options: &SessionOptions, history: &ChatHistory) -> u64 {
    let messages = history.messages();
    let tools = options.tools.clone().for_session(&messages);
    context_estimate(&options.system, &messages, &*tools)
}

/// Whether enough of the conversation is not summarized yet for a compaction to make it smaller.
pub(crate) fn is_compactable(options: &SessionOptions, history: &ChatHistory) -> bool {
    let context = options.context;
    let estimate = estimate(options, history);
    let limit =
        effective_working_set_limit(context.window, context.reserve, context.working_set_tokens);
    estimate > context.window.saturating_sub(context.reserve)
        || compactable(&history.messages(), deep_keep_tokens(limit, estimate))
}
