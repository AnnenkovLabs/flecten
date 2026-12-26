//! One compaction as the user sees it: a row that starts and ends once.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::hash::uuid;
use fl_events::EventKind;
use fl_ports::EventSink;
use fl_proto::compaction::{
    CompactionProgress, CompactionReason, CompactionStatus, CompactionTrigger,
};

use crate::options::CompactionRequest;

struct State {
    id: Option<String>,
    trigger: CompactionTrigger,
    focus: Option<String>,
    started: bool,
    open: bool,
}

/// A compaction from its announcement to exactly one end. A step that never summarizes announces
/// nothing, so a routine check of the context leaves no trace. Clones are the same compaction.
#[derive(Clone)]
pub(crate) struct CompactionLife {
    emit: EventSink,
    state: Arc<Mutex<State>>,
}

impl CompactionLife {
    pub fn new(emit: EventSink) -> Self {
        Self {
            emit,
            state: Arc::new(Mutex::new(State {
                id: None,
                trigger: CompactionTrigger::Automatic,
                focus: None,
                started: false,
                open: false,
            })),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes over what a request already said about itself.
    pub fn adopt(&self, request: Option<&CompactionRequest>, trigger: CompactionTrigger) {
        *self.state() = State {
            id: request.and_then(|request| request.id.clone()),
            trigger: request
                .and_then(|request| request.trigger)
                .unwrap_or(trigger),
            focus: request.and_then(|request| request.focus.clone()),
            started: request.is_some_and(|request| request.started),
            open: request.is_some_and(|request| request.id.is_some()),
        };
    }

    pub fn id(&self) -> Option<String> {
        self.state().id.clone()
    }

    pub fn trigger(&self) -> CompactionTrigger {
        self.state().trigger
    }

    /// Announces the start, once.
    pub fn start(&self, before: u64) {
        let progress = {
            let mut state = self.state();
            if state.started {
                return;
            }
            state.started = true;
            state.open = true;
            progress(&mut state, CompactionStatus::Started)
        };
        (self.emit)(EventKind::ContextCompaction(CompactionProgress {
            before: Some(before),
            ..progress
        }));
    }

    /// `context.compacted` was sent, which is an end of its own.
    pub fn completed(&self) {
        self.state().open = false;
    }

    /// Ends the row that has no `context.compacted`. `detail` explains the reason `error`.
    pub fn end(&self, reason: CompactionReason, detail: Option<&str>) {
        let progress = {
            let mut state = self.state();
            if !std::mem::take(&mut state.open) {
                return;
            }
            let status = if reason == CompactionReason::Aborted {
                CompactionStatus::Cancelled
            } else {
                CompactionStatus::Failed
            };
            progress(&mut state, status)
        };
        let detail = detail.filter(|_| reason == CompactionReason::Error);
        (self.emit)(EventKind::ContextCompaction(CompactionProgress {
            reason: Some(reason),
            detail: detail.map(str::to_owned),
            ..progress
        }));
    }
}

fn progress(state: &mut State, status: CompactionStatus) -> CompactionProgress {
    let id = state.id.get_or_insert_with(|| format!("c_{}", uuid()));
    CompactionProgress {
        id: id.clone(),
        status,
        trigger: state.trigger,
        before: None,
        focus: state.focus.clone().filter(|focus| !focus.is_empty()),
        reason: None,
        detail: None,
    }
}
