//! How an answer can end without being finished, as errors.

use fl_base::Error;
use fl_proto::str_enum;

use crate::error::{FailureKind, Origin, ProviderError, TransportReason};
use crate::stream_error::StreamFailure;

const POLICY_CODE: &str = "content_policy_violation";

str_enum!(
    /// Why a model or its provider would not answer.
    Refusal { Refusal = "refusal", ContentFilter = "content_filter", Safety = "safety" }
);

/// An error of a stream with a text of its own. `Unknown` is not tried again.
pub fn stream_error(kind: FailureKind, message: impl Into<String>) -> Error {
    ProviderError::new(Origin::Stream(kind)).error(message)
}

/// The provider sent an error instead of the rest of its answer.
pub fn stream_failed(failure: &StreamFailure) -> Error {
    failure.error(failed_text(failure.kind.as_str(), &failure.message))
}

/// The provider refused the prompt for its content.
pub fn stream_blocked(message: &str) -> Error {
    policy_error(failed_text(Refusal::Safety.as_str(), message))
}

/// The answer ended with a refusal.
pub fn stream_refused(refusal: Refusal) -> Error {
    policy_error(format!(
        "provider stream stopped: finish reason: {}",
        refusal.as_str()
    ))
}

/// The answer ended without `terminal`, its last event.
pub fn stream_incomplete(terminal: &str) -> Error {
    let message = format!("provider stream incomplete: stream error: network; missing {terminal}");
    stream_error(FailureKind::Network, message)
}

/// An error on the way to `terminal`. A lost connection becomes an incomplete stream, and every
/// other error stays what it is.
pub fn stream_interrupted(error: Error, terminal: &str) -> Error {
    let is_lost = ProviderError::of(&error)
        .is_some_and(|detail| detail.origin == Origin::Transport(TransportReason::Network));
    if !is_lost {
        return error;
    }
    let message =
        format!("provider stream incomplete: stream error: network; interrupted before {terminal}");
    stream_error(FailureKind::Network, message).with_source(error)
}

fn failed_text(kind: &str, message: &str) -> String {
    let reason = format!("stream error: {kind}");
    let detail = if reason.contains(message) {
        String::new()
    } else {
        format!(": {message}")
    };
    format!("provider stream failed: {reason}{detail}")
}

fn policy_error(message: String) -> Error {
    ProviderError {
        provider_code: Some(POLICY_CODE.to_owned()),
        ..ProviderError::new(Origin::Stream(FailureKind::Unknown))
    }
    .error(message)
}
