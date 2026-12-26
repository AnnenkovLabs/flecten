//! Errors with a receipt: what is known about the answer that failed.

use fl_base::Error;
use fl_base::redact::redact;
use fl_events::provider::ProviderResponse;

use crate::error::{FailureKind, Origin, ProviderError};

/// The error of an answer that broke its contract. A cause that is known adds its status, limits
/// and code, and decides whether another try can help.
pub fn response_error(response: ProviderResponse, cause: Option<Error>) -> Error {
    let message = match &cause {
        Some(cause) if response.outcome == "provider_error" && !cause.message.is_empty() => {
            cause.message.clone()
        }
        _ => {
            let missing = if response.outcome == "incomplete" {
                "; missing [DONE]"
            } else {
                ""
            };
            format!(
                "provider stream contract failed: {}{missing}",
                response.outcome
            )
        }
    };
    let known = cause.as_ref().and_then(ProviderError::of).cloned();
    let kind = known
        .as_ref()
        .map(ProviderError::step_kind)
        .filter(|kind| kind.is_retryable());
    let origin = Origin::Response(kind.unwrap_or(FailureKind::BadRequest));
    let detail = ProviderError {
        origin,
        response: Some(Box::new(response)),
        ..known.unwrap_or_else(|| ProviderError::new(origin))
    };
    let error = detail.error(message);
    match cause {
        Some(cause) => error.with_source(cause),
        None => error,
    }
}

/// An identifier from a provider for a receipt. Anything but a short plain name becomes
/// `[invalid]`, so no text of a provider gets into the record.
pub fn response_label(value: &str) -> String {
    let safe = redact(value);
    let is_label = (1..=128).contains(&safe.len())
        && safe
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(&byte));
    if is_label {
        safe.into_owned()
    } else {
        "[invalid]".to_owned()
    }
}
