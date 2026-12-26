//! What is known about an answer, whether it ends well or not.

use fl_base::Error;
use fl_base::time::now_ms;
use fl_events::provider::{ProviderResponse, ReportedUsage, ResponseStatus};
use fl_provider_wire::{
    HttpResponse, ProviderRuntime, response_error, response_label, sanitize_body,
};

use crate::compat::set_header;

pub(super) struct Receipt {
    pub evidence: ProviderResponse,
    started: i64,
}

/// A text of the provider without the secrets of this request.
pub(super) fn sanitized(text: &str, runtime: &ProviderRuntime) -> String {
    let mut headers = runtime.headers.clone();
    if let Some(key) = &runtime.api_key {
        // A key that cannot be a header was never sent, and there is nothing to hide.
        let _ = set_header(&mut headers, "authorization", key);
    }
    sanitize_body(text, &headers)
}

/// An identifier of the provider, safe to keep.
pub(super) fn label(text: &str, runtime: &ProviderRuntime) -> String {
    response_label(&sanitized(text, runtime))
}

impl Receipt {
    pub fn new(response: &HttpResponse, runtime: &ProviderRuntime, started: i64) -> Self {
        let request_id = response
            .header("x-request-id")
            .or_else(|| response.header("request-id"));
        let evidence = ProviderResponse {
            protocol: "openai-chat".to_owned(),
            provider: None,
            model: None,
            attempt_id: None,
            requested: None,
            status: ResponseStatus::Failed,
            outcome: "incomplete".to_owned(),
            request_id: request_id.map(|id| label(id, runtime)),
            original_finish_reason: None,
            frames: 0,
            invalid_frames: 0,
            unsupported_frames: 0,
            text_bytes: 0,
            reasoning_bytes: 0,
            tool_calls: 0,
            usage: ReportedUsage::Missing,
            terminal: false,
            duration_ms: 0.0,
        };
        Self { evidence, started }
    }

    pub fn snapshot(&self, outcome: &str, status: ResponseStatus) -> ProviderResponse {
        ProviderResponse {
            status,
            outcome: outcome.to_owned(),
            duration_ms: (now_ms() - self.started) as f64,
            ..self.evidence.clone()
        }
    }

    /// The error of an answer that failed, with what caused it.
    pub fn failure(&self, outcome: &str, cause: Option<Error>) -> Error {
        response_error(self.snapshot(outcome, ResponseStatus::Failed), cause)
    }

    pub fn fail(&self, outcome: &str) -> Error {
        self.failure(outcome, None)
    }
}
