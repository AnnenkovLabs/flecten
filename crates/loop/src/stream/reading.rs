//! Takes in the answer of a model piece by piece.

use std::collections::HashSet;
use std::mem;
use std::sync::Arc;
use std::time::Duration;

use fl_base::Result;
use fl_base::strings::trim;
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::{EventKind, ToolCall, Usage};
use fl_ports::{EventSink, ModelStream, PreparedCall};
use fl_provider_wire::{OutputIssue, output_error};
use fl_text::{Repetition, RepetitionChannel, RepetitionGuard};
use fl_tool_exec::SpeculativeReadDispatcher;
use futures_util::StreamExt;
use serde_json::Value;

use super::idle::IdleLimit;
use super::presentation::Presentation;
use super::receipts::Receipts;

/// A loop the model fell into, and where.
pub type FoundLoop = (Repetition, RepetitionChannel);

pub(super) struct Reading<'a> {
    pub emit: EventSink,
    pub idle: Arc<IdleLimit>,
    pub speculative: Option<Arc<SpeculativeReadDispatcher>>,
    pub presentation: &'a Presentation,
    pub receipts: Receipts<'a>,

    pub text: String,
    pub reasoning: String,
    pub calls: Vec<ToolCall>,
    pub provider_data: Option<Value>,
    pub stop: StopReason,

    is_complete: bool,
    call_ids: HashSet<String>,
    text_guard: RepetitionGuard,
    reasoning_guard: RepetitionGuard,
}

impl<'a> Reading<'a> {
    pub fn new(
        model: &str,
        emit: EventSink,
        idle: Arc<IdleLimit>,
        speculative: Option<Arc<SpeculativeReadDispatcher>>,
        presentation: &'a Presentation,
        total: &'a mut Usage,
    ) -> Self {
        Self {
            receipts: Receipts::new(model, emit.clone(), total),
            emit,
            idle,
            speculative,
            presentation,
            text: String::new(),
            reasoning: String::new(),
            calls: Vec::new(),
            provider_data: None,
            stop: StopReason::End,
            is_complete: false,
            call_ids: HashSet::new(),
            text_guard: RepetitionGuard::default(),
            reasoning_guard: RepetitionGuard::default(),
        }
    }

    /// Reads to the end, or up to the piece that shows a loop.
    pub async fn read(&mut self, mut stream: ModelStream) -> Result<Option<FoundLoop>> {
        let idle = self.idle.clone();
        let silence = idle.passed();
        tokio::pin!(silence);
        loop {
            let event = tokio::select! {
                biased;
                event = stream.next() => event,
                error = &mut silence => return Err(error),
            };
            let Some(event) = event else {
                break;
            };
            let event = event?;
            self.idle.touch(Duration::ZERO);
            let found = self.take(event);
            if found.is_some() {
                return Ok(found);
            }
        }
        self.check()?;
        let text = self.text_guard.finish();
        let found = text.map(|found| (found, RepetitionChannel::Output));
        Ok(found.or_else(|| {
            let found = self.reasoning_guard.finish()?;
            Some((found, RepetitionChannel::Reasoning))
        }))
    }

    fn take(&mut self, event: ModelEvent) -> Option<FoundLoop> {
        match event {
            ModelEvent::Response { response } => self.receipts.record(response),
            ModelEvent::Text { delta } => {
                self.text.push_str(&delta);
                if let Some(found) = self.text_guard.push(&delta) {
                    return Some((found, RepetitionChannel::Output));
                }
                self.presentation.text(delta);
            }
            ModelEvent::Reasoning { delta } => {
                self.reasoning.push_str(&delta);
                if let Some(found) = self.reasoning_guard.push(&delta) {
                    return Some((found, RepetitionChannel::Reasoning));
                }
                self.presentation.reasoning(delta);
            }
            ModelEvent::ToolCall {
                id,
                name,
                args,
                extra_content,
            } => {
                let is_new = self.call_ids.insert(id.clone()) && !id.is_empty();
                let call = ToolCall {
                    id,
                    name,
                    args,
                    extra_content,
                };
                if let Some(speculative) = self.speculative.as_ref().filter(|_| is_new) {
                    speculative.dispatch(&call);
                }
                self.calls.push(call);
            }
            ModelEvent::ProviderData { data } => self.provider_data = Some(data),
            ModelEvent::ToolCallProgress { index, name, delta } => {
                (self.emit)(EventKind::ToolCallProgress {
                    index,
                    name: name.filter(|name| !name.is_empty()),
                    delta: delta.filter(|delta| !delta.is_empty()),
                });
            }
            ModelEvent::Usage {
                provider,
                model,
                usage,
                ..
            } => self.receipts.charge(provider, model, usage),
            ModelEvent::Route {
                provider,
                model,
                reason,
            } => self.receipts.reroute(provider, model, reason),
            ModelEvent::Done { reason, response } => {
                self.is_complete = true;
                self.stop = reason;
                if let Some(response) = response {
                    self.receipts.record(response);
                }
            }
        }
        None
    }

    fn check(&self) -> Result<()> {
        let is_blank = |call: &ToolCall| trim(&call.id).is_empty() || trim(&call.name).is_empty();
        let issue = if !self.is_complete {
            OutputIssue::MissingTerminal
        } else if self.call_ids.len() != self.calls.len() {
            OutputIssue::DuplicateToolCallId
        } else if self.calls.iter().any(is_blank) {
            OutputIssue::IncompleteToolCall
        } else if self.stop == StopReason::ToolUse && self.calls.is_empty() {
            OutputIssue::MissingToolCall
        } else {
            return Ok(());
        };
        Err(output_error(issue, None))
    }

    /// The calls as the executor will see them: replay and later steps must know the same
    /// arguments. A cut answer keeps what the model wrote, so that it can correct it. The second
    /// list has the ids of the repaired calls.
    pub fn take_calls(
        &mut self,
        prepare: impl Fn(&ToolCall) -> Option<PreparedCall>,
        is_cut: bool,
    ) -> (Vec<ToolCall>, Vec<String>) {
        let mut calls = mem::take(&mut self.calls);
        let mut repaired = Vec::new();
        for call in calls.iter_mut().filter(|_| !is_cut) {
            if let Some(ready) = prepare(call) {
                *call = ready.call;
                if ready.repaired {
                    repaired.push(call.id.clone());
                }
            }
        }
        (calls, repaired)
    }
}
