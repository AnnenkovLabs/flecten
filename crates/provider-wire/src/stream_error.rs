//! Errors that a provider writes into its answer, and prompts that are too long.

use std::time::Duration;

use fl_base::Error;
use fl_base::error::LimitKind;
use fl_base::json::JsonObject;
use fl_base::strings::trim;
use fl_base::time::now_ms;
use serde_json::Value;

use crate::error::{CONTEXT_LENGTH_EXCEEDED, FailureKind, Origin, ProviderError};
use crate::rate_limit::{QuotaScope, error_object, marker, parse_rate_limit, record_rate_limit};

const RATE_LIMIT_CODES: [&str; 10] = [
    "rate_limit",
    "rate_limit_error",
    "rate_limit_exceeded",
    "rate_limited",
    "upstream_rate_limited",
    "too_many_requests",
    "resource_exhausted",
    "quota_exceeded",
    "usage_limit_reached",
    "usage_limit_exceeded",
];

/// The same request fails the same way again.
const FINAL_CODES: [&str; 24] = [
    "invalid_request",
    "invalid_request_error",
    "invalid_argument",
    "failed_precondition",
    "bad_request",
    "authentication_error",
    "unauthenticated",
    "permission_error",
    "permission_denied",
    "not_found",
    "not_found_error",
    CONTEXT_LENGTH_EXCEEDED,
    "context_window_exceeded",
    "token_limit_exceeded",
    "max_tokens_exceeded",
    "request_too_large",
    "string_above_max_length",
    "content_policy_violation",
    "insufficient_quota",
    "insufficient_credits",
    "billing_error",
    "billing_hard_limit_reached",
    "billing_not_active",
    "payment_required",
];

/// Failures of the service itself, which another try can get past.
const TRANSIENT_CODES: [&str; 28] = [
    "server_error",
    "internal",
    "internal_error",
    "internal_server_error",
    "api_error",
    "api_connection_error",
    "upstream_error",
    "provider_error",
    "stream_error",
    "connection_error",
    "network_error",
    "bad_gateway",
    "overloaded",
    "overloaded_error",
    "server_overloaded",
    "server_is_overloaded",
    "engine_overloaded",
    "engine_overloaded_error",
    "capacity_exceeded",
    "slow_down",
    "service_unavailable",
    "service_unavailable_error",
    "unavailable",
    "timeout",
    "timeout_error",
    "gateway_timeout",
    "deadline_exceeded",
    "aborted",
];

/// Names of the event that brings the error, which say nothing about its cause.
const EVENT_NAMES: [&str; 2] = ["error", "response.failed"];

const ANTHROPIC_OVERFLOW: [&str; 5] = [
    "prompt is too long",
    "exceed context limit",
    "maximum context length",
    "context length exceeded",
    "too many tokens",
];

const GEMINI_OVERFLOW: [&str; 3] = [
    "input token count",
    "exceeds the maximum number of tokens",
    "token count exceeds",
];

/// What an error inside an answer says.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamFailure {
    /// `RateLimit`, `Server`, or `Unknown` when another try cannot help.
    pub kind: FailureKind,
    pub message: String,
    pub provider_code: Option<String>,
    pub status: Option<u16>,
    pub limit_kind: Option<LimitKind>,
    pub reset_at: Option<i64>,
    pub retry_after: Option<Duration>,
}

impl StreamFailure {
    /// The error with a text of the caller, for example without secrets.
    pub fn error(&self, message: impl Into<String>) -> Error {
        ProviderError {
            status: self.status,
            retry_after: self.retry_after,
            limit_kind: self.limit_kind,
            reset_at: self.reset_at,
            provider_code: self.provider_code.clone(),
            ..ProviderError::new(Origin::Stream(self.kind))
        }
        .error(message)
    }
}

/// Reads an error of a stream. A limit in it is remembered for the next requests of `scope`.
pub fn read_stream_failure(payload: &Value, fallback: &str, scope: &QuotaScope) -> StreamFailure {
    let mut failure = classify(payload, fallback);
    let hint = (failure.kind == FailureKind::RateLimit).then_some(429);
    let limit = parse_rate_limit(failure.status.or(hint), None, Some(payload), now_ms());
    if let Some(limit) = limit.filter(|limit| limit.limited) {
        record_rate_limit(scope, &limit);
        failure.limit_kind = limit.kind;
        failure.reset_at = limit.reset_at;
        failure.retry_after = limit.retry_after;
    }
    failure
}

/// The status inside an error object: `status` or a numeric `code`.
fn status_of(error: &JsonObject) -> Option<&Value> {
    ["status", "code"]
        .into_iter()
        .filter_map(|key| error.get(key))
        .find(|value| value.is_number())
}

/// Whether an answer says that the prompt does not fit into the context window. Anthropic and
/// Gemini have no code for it, only a sentence.
pub fn is_context_overflow(status: Option<u16>, body: &Value) -> bool {
    let Some(error) = error_object(body) else {
        return false;
    };
    let Some(message) = error.get("message").and_then(Value::as_str) else {
        return false;
    };
    let message = message.to_lowercase();
    let is_bad_request = match status_of(error) {
        Some(inner) => inner.as_f64() == Some(400.0),
        None => status == Some(400),
    };
    let says = |phrases: &[&str]| phrases.iter().any(|phrase| message.contains(phrase));
    let is = |key: &str, value: &str| marker(error, key).as_deref() == Some(value);
    (is_bad_request || is("type", "invalid_request_error")) && says(&ANTHROPIC_OVERFLOW)
        || (is_bad_request || is("status", "invalid_argument")) && says(&GEMINI_OVERFLOW)
}

pub(crate) fn classify(payload: &Value, fallback: &str) -> StreamFailure {
    let plain = |message: &str| StreamFailure {
        kind: FailureKind::Server,
        message: message.to_owned(),
        provider_code: None,
        status: None,
        limit_kind: None,
        reset_at: None,
        retry_after: None,
    };
    let text = payload
        .as_str()
        .or_else(|| payload.get("error")?.as_str())
        .map(trim);
    if let Some(text) = text.filter(|text| !text.is_empty()) {
        return plain(text);
    }
    let Some(error) = error_object(payload) else {
        return plain(fallback);
    };

    let status = status_of(error)
        .and_then(Value::as_u64)
        .and_then(|status| status.try_into().ok());
    let is_overflow = is_context_overflow(None, payload);
    let [code, kind, state] = ["code", "type", "status"].map(|key| marker(error, key));
    let markers = [&code, &kind, &state];
    let find = |known: &[&str]| {
        markers
            .iter()
            .filter_map(|marker| marker.as_ref())
            .find(|m| known.contains(&m.as_str()))
    };
    let (is_final, is_limited) = (find(&FINAL_CODES), find(&RATE_LIMIT_CODES));
    let provider_code = if is_overflow {
        Some(CONTEXT_LENGTH_EXCEEDED.to_owned())
    } else if let Some(known) = is_final {
        Some(known.clone())
    } else if status == Some(402) {
        Some("payment_required".to_owned())
    } else {
        is_limited
            .or_else(|| markers.into_iter().find_map(Option::as_ref))
            .cloned()
    };
    let mut names = markers.iter().filter_map(|marker| marker.as_deref());
    let is_named = names.any(|name| !EVENT_NAMES.contains(&name));
    let is_refused = status.is_some_and(|s| (400..500).contains(&s) && s != 408 && s != 429);
    let failure = if is_overflow || is_final.is_some() || is_refused {
        FailureKind::Unknown
    } else if status == Some(429) || is_limited.is_some() {
        FailureKind::RateLimit
    } else if status.is_some() || !is_named || find(&TRANSIENT_CODES).is_some() {
        FailureKind::Server
    } else {
        // An error the provider named itself, such as `model_error`, comes back the same.
        FailureKind::Unknown
    };

    let primary = kind.or(state);
    let tag = match (primary, code) {
        (Some(primary), Some(code)) if primary != code => Some(format!("{primary} ({code})")),
        (None, Some(code)) => Some(format!("error ({code})")),
        (primary, _) => primary,
    };
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .map(trim)
        .unwrap_or_default();
    let message = match (tag, message) {
        (Some(tag), "") => format!("{fallback} ({tag})"),
        (Some(tag), message) => format!("{tag}: {message}"),
        (None, "") => fallback.to_owned(),
        (None, message) => message.to_owned(),
    };
    StreamFailure {
        kind: failure,
        provider_code,
        status,
        ..plain(&message)
    }
}
