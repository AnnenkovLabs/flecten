//! What GitHub says when it refuses.

use fl_base::redact::redact;
use fl_base::{Code, Error, Result, strings, utf16};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Why GitHub refused a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Auth,
    NotFound,
    Forbidden,
    Rate,
    Network,
    Invalid,
}

/// An error of GitHub, told apart by `failure_kind`.
pub fn failure(kind: FailureKind, message: &str) -> Error {
    let text = redact(strings::trim(message));
    Error::new(Code::new("github"), utf16::head(&text, 400)).with_detail(kind)
}

pub fn failure_kind(error: &Error) -> Option<FailureKind> {
    error.detail::<FailureKind>().copied()
}

pub(super) fn unexpected() -> Error {
    failure(
        FailureKind::Invalid,
        "GitHub returned an unexpected response.",
    )
}

pub(super) fn parse<T: DeserializeOwned>(value: Value) -> Result<T> {
    fl_base::json::from_value(value).map_err(|_| unexpected())
}

pub(super) fn kind_of(status: u16, headers: &[(String, &str)], types: &[&str]) -> FailureKind {
    let header = |name: &str| {
        headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| *value)
    };
    let has = |kind: &str| types.contains(&kind);
    let limited = status == 403
        && (header("x-ratelimit-remaining") == Some("0") || header("retry-after").is_some());
    if status == 429 || limited || has("RATE_LIMITED") {
        FailureKind::Rate
    } else if status == 401 || has("UNAUTHORIZED") || has("AUTHENTICATION_REQUIRED") {
        FailureKind::Auth
    } else if status == 404 || has("NOT_FOUND") {
        FailureKind::NotFound
    } else if status == 403 || has("FORBIDDEN") || has("INSUFFICIENT_SCOPES") {
        FailureKind::Forbidden
    } else if status == 0 || status >= 500 {
        FailureKind::Network
    } else {
        FailureKind::Invalid
    }
}

/// The `errors` of a GraphQL answer, as types and messages.
pub(super) fn graph_errors(raw: &Value) -> Vec<(String, String)> {
    let entries = raw["errors"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let read = |item: &'_ Value| -> Option<(String, String)> {
        let kind = item["type"].as_str().unwrap_or_default();
        Some((kind.to_owned(), item["message"].as_str()?.to_owned()))
    };
    // A list with anything else in it is that of a REST refusal.
    entries
        .iter()
        .map(read)
        .collect::<Option<_>>()
        .unwrap_or_default()
}

pub(super) fn refusal(raw: &Value, status: u16, fallback: &str) -> (Vec<String>, String) {
    let graph = graph_errors(raw);
    if !graph.is_empty() {
        let (types, messages): (Vec<_>, Vec<_>) = graph.into_iter().unzip();
        return (types, messages.join("\n"));
    }
    let Some(message) = raw["message"].as_str() else {
        return (Vec::new(), fallback.to_owned());
    };
    let details = raw["errors"].as_array().filter(|_| status == 422);
    let details = details
        .into_iter()
        .flatten()
        .filter_map(|error| error.as_str().or_else(|| error["message"].as_str()));
    let lines: Vec<&str> = std::iter::once(message)
        .chain(details)
        .filter(|line| !line.is_empty())
        .collect();
    (Vec::new(), lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::refusal;

    #[test]
    fn a_rejected_request_says_why() {
        let raw = serde_json::json!({
            "message": "Validation Failed",
            "errors": ["first", { "message": "second" }]
        });
        assert_eq!(
            refusal(&raw, 422, "x").1,
            "Validation Failed\nfirst\nsecond"
        );
        assert_eq!(refusal(&raw, 409, "x").1, "Validation Failed");
    }
}
