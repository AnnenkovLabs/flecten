//! One request on one route, with its receipt.

use std::time::Instant;

use fl_base::hash::uuid;
use fl_base::{Abort, Error};
use fl_events::provider::{ModelEvent, ProviderResponse, ReportedUsage, ResponseStatus};
use fl_ports::ModelStream;
use futures_util::{StreamExt, stream};

use crate::error::{Origin, ProviderError};

/// The route a request takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptTarget {
    pub provider: String,
    pub model: String,
    pub protocol: String,
}

/// The events of `source` with the route on every usage and receipt, so each attempt is billed at
/// its own price. An attempt that fails without a receipt gets one before its error.
pub fn provider_attempt(source: ModelStream, target: AttemptTarget, signal: Abort) -> ModelStream {
    let mut attempt = Attempt {
        target,
        id: uuid(),
        started: Instant::now(),
        signal,
        has_receipt: false,
        is_reported: false,
        frames: 0,
        text_bytes: 0,
        reasoning_bytes: 0,
        tool_calls: 0,
    };
    source
        .flat_map(move |item| {
            let (receipt, item) = match item {
                Ok(event) => (None, Ok(attempt.pass(event))),
                Err(error) => (attempt.receipt_of(&error).map(Ok), Err(error)),
            };
            stream::iter(receipt.into_iter().chain([item]))
        })
        .boxed()
}

struct Attempt {
    target: AttemptTarget,
    id: String,
    started: Instant,
    signal: Abort,
    has_receipt: bool,
    is_reported: bool,
    frames: u64,
    text_bytes: u64,
    reasoning_bytes: u64,
    tool_calls: u64,
}

impl Attempt {
    fn pass(&mut self, mut event: ModelEvent) -> ModelEvent {
        match &mut event {
            ModelEvent::Usage {
                provider,
                model,
                attempt_id,
                ..
            } => {
                self.is_reported = true;
                self.frames += 1;
                *provider = Some(self.target.provider.clone());
                *model = Some(self.target.model.clone());
                *attempt_id = Some(self.id.clone());
            }
            ModelEvent::Response { response } => {
                self.has_receipt = true;
                self.stamp(response, true);
            }
            ModelEvent::Done { reason, response } => {
                self.has_receipt = true;
                match response {
                    Some(response) => self.stamp(response, true),
                    None => {
                        let status = ResponseStatus::Complete;
                        *response = Some(self.receipt(reason.as_str(), status, true));
                    }
                }
            }
            ModelEvent::Text { delta } => {
                self.frames += 1;
                self.text_bytes += delta.len() as u64;
            }
            ModelEvent::Reasoning { delta } => {
                self.frames += 1;
                self.reasoning_bytes += delta.len() as u64;
            }
            ModelEvent::ToolCall { .. } => {
                self.frames += 1;
                self.tool_calls += 1;
            }
            ModelEvent::ToolCallProgress { .. } => self.frames += 1,
            ModelEvent::ProviderData { .. } | ModelEvent::Route { .. } => {}
        }
        event
    }

    fn stamp(&self, response: &mut ProviderResponse, requested: bool) {
        response.provider = Some(self.target.provider.clone());
        response.model = Some(self.target.model.clone());
        response.attempt_id = Some(self.id.clone());
        response.requested = Some(requested);
    }

    fn receipt(
        &self,
        outcome: &str,
        status: ResponseStatus,
        requested: bool,
    ) -> Box<ProviderResponse> {
        let mut response = ProviderResponse {
            protocol: self.target.protocol.clone(),
            provider: None,
            model: None,
            attempt_id: None,
            requested: None,
            status,
            outcome: outcome.to_owned(),
            request_id: None,
            original_finish_reason: None,
            frames: self.frames,
            invalid_frames: 0,
            unsupported_frames: 0,
            text_bytes: self.text_bytes,
            reasoning_bytes: self.reasoning_bytes,
            tool_calls: self.tool_calls,
            usage: if self.is_reported {
                ReportedUsage::Reported
            } else {
                ReportedUsage::Missing
            },
            terminal: status == ResponseStatus::Complete,
            duration_ms: self.started.elapsed().as_millis() as f64,
        };
        self.stamp(&mut response, requested);
        Box::new(response)
    }

    /// The receipt of a failure, unless one went out already.
    fn receipt_of(&mut self, error: &Error) -> Option<ModelEvent> {
        if std::mem::replace(&mut self.has_receipt, true) {
            return None;
        }
        let detail = ProviderError::of(error);
        let requested = detail.is_none_or(|detail| detail.requested);
        if let Some(original) = detail.and_then(|detail| detail.response.clone()) {
            let mut response = original;
            self.stamp(&mut response, requested);
            return Some(ModelEvent::Response { response });
        }
        let outcome = match detail.map(|detail| detail.origin) {
            Some(Origin::Output(issue)) => issue.as_str(),
            Some(Origin::Transport(reason)) => reason.as_str(),
            _ if self.signal.is_aborted() || error.is_cancelled() => "aborted",
            _ => "provider_failure",
        };
        let response = self.receipt(outcome, ResponseStatus::Failed, requested);
        Some(ModelEvent::Response { response })
    }
}
