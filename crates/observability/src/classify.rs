//! Typed diagnostic fields of a failure, without its message.

use std::io::ErrorKind;

use fl_base::Error;
use fl_base::error::{Limit, MissingKey, ProjectLocked, codes};
use fl_base::redact::redact;
use fl_base::strings::trim;
use fl_base::utf16;
use fl_events::tool::ToolResult;
use fl_ports::{ProviderFailure, tool_failure_kind};
use serde::Serialize;
use serde_json::Value;

/// What may be said about a thrown error.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FailureClassification {
    pub error_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_outcome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_name: Option<String>,
}

/// What may be said about a failed tool call.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ToolFailureDetail {
    pub error_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errno: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_event: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_by: Option<String>,
}

const KNOWN_TOOL_FAILURE_KINDS: [&str; 12] = [
    "timeout",
    "aborted",
    "permission",
    "sandbox",
    "approval",
    "hook",
    "transient",
    "client",
    "validation",
    "tool_not_loaded",
    "unknown_tool",
    "invalid_args",
];

/// A code or name cut to a safe token.
pub(crate) fn safe_code_token(value: &str) -> String {
    utf16::head(trim(&redact(value)), 64).to_owned()
}

fn limit_name(kind: fl_base::error::LimitKind) -> Option<String> {
    serde_json::to_value(kind).ok()?.as_str().map(str::to_owned)
}

fn errno(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NotFound => "ENOENT",
        ErrorKind::PermissionDenied => "EACCES",
        ErrorKind::AlreadyExists => "EEXIST",
        ErrorKind::ConnectionRefused => "ECONNREFUSED",
        ErrorKind::ConnectionReset => "ECONNRESET",
        ErrorKind::BrokenPipe => "EPIPE",
        ErrorKind::TimedOut => "ETIMEDOUT",
        ErrorKind::AddrInUse => "EADDRINUSE",
        ErrorKind::NotADirectory => "ENOTDIR",
        ErrorKind::IsADirectory => "EISDIR",
        ErrorKind::DirectoryNotEmpty => "ENOTEMPTY",
        ErrorKind::StorageFull => "ENOSPC",
        ErrorKind::ReadOnlyFilesystem => "EROFS",
        _ => "EIO",
    }
}

fn named(kind: &str, code: Option<&str>, name: &str) -> FailureClassification {
    FailureClassification {
        error_kind: kind.to_owned(),
        error_code: code.map(str::to_owned),
        error_name: Some(name.to_owned()),
        ..FailureClassification::default()
    }
}

/// Classifies an error. `provider` is what the provider layer knows about it, if it made it.
pub fn classify_failure(error: &Error, provider: Option<ProviderFailure>) -> FailureClassification {
    let code = error.code.as_str();
    if error.detail::<MissingKey>().is_some() {
        return named("missing_api_key", Some(code), "MissingKeyError");
    }
    if let Some(limit) = error.detail::<Limit>() {
        return FailureClassification {
            limit_kind: limit_name(limit.kind),
            ..named("provider_limit", Some(code), "LimitError")
        };
    }
    match provider {
        Some(ProviderFailure::Response { outcome }) => {
            let outcome = safe_code_token(&outcome);
            return FailureClassification {
                response_outcome: Some(if outcome.is_empty() {
                    "unknown".to_owned()
                } else {
                    outcome
                }),
                retryable: Some(error.retry().allowed),
                ..named("provider_stream", Some(code), "ProviderResponseError")
            };
        }
        Some(ProviderFailure::Transport {
            reason,
            provider_code,
            limit_kind,
        }) => {
            return FailureClassification {
                http_status: error.status().map(i64::from),
                provider_code: provider_code
                    .filter(|c| !c.is_empty())
                    .map(|c| safe_code_token(&c)),
                limit_kind: limit_kind.and_then(limit_name),
                retryable: Some(error.retry().allowed),
                ..named(&format!("transport_{reason}"), Some(code), "TransportError")
            };
        }
        None => {}
    }
    if let Some(kind) = tool_failure_kind(error) {
        return named(&format!("tool_{}", kind.as_str()), None, "ToolFailure");
    }
    if error.detail::<ProjectLocked>().is_some() || error.code == codes::PROJECT_LOCKED {
        return named("project_locked", None, "ProjectLockedError");
    }
    if error.code == codes::CANCELLED {
        return named("aborted", None, "AbortError");
    }
    if let Some(io) = error.io_error() {
        return named("os_error", Some(errno(io.kind())), "Error");
    }
    let is_harness = [
        codes::INVALID_INPUT,
        codes::PROVIDER_FAILED,
        codes::CONTEXT_OVERFLOW,
        codes::PROVIDER_LIMIT,
    ]
    .contains(&error.code);
    if is_harness {
        return named(code, Some(code), "HarnessError");
    }
    named("runtime_error", None, "Error")
}

/// The failure kind and codes of a failed tool result.
pub fn classify_tool_failure_detail(result: &ToolResult) -> ToolFailureDetail {
    let Some(data) = result.data.as_ref().and_then(Value::as_object) else {
        return ToolFailureDetail {
            error_kind: "execution_error".to_owned(),
            ..ToolFailureDetail::default()
        };
    };
    let text = |key: &str| data.get(key).and_then(Value::as_str);
    let token = |value: Option<&str>| value.map(safe_code_token).filter(|t| !t.is_empty());
    let number = |key: &str| match data.get(key) {
        Some(Value::Number(number)) => Some(number.clone()),
        _ => None,
    };
    let exit_code = number("exitCode").filter(|n| n.as_f64() != Some(0.0));
    let http_status = number("status");
    let errno = token(text("errorCode"));
    let kind = text("kind");
    let hook_event = token(text("event").filter(|_| kind == Some("hook")));
    let approval_by = token(text("by").filter(|_| kind == Some("approval")));
    let known = |value: &&str| KNOWN_TOOL_FAILURE_KINDS.contains(value);
    let flag = |key: &str| data.get(key) == Some(&Value::Bool(true));
    let status = http_status.as_ref().and_then(serde_json::Number::as_f64);
    let error_kind = if let Some(found) = text("errorKind")
        .filter(known)
        .or_else(|| kind.filter(known))
    {
        found
    } else if flag("timedOut") {
        "timeout"
    } else if flag("aborted") {
        "aborted"
    } else if status.is_some_and(|s| (500.0..=599.0).contains(&s)) {
        "transient"
    } else if status.is_some_and(|s| (400.0..=499.0).contains(&s)) {
        "client"
    } else if errno.is_some() {
        "os_error"
    } else if exit_code.is_some() {
        "exit_nonzero"
    } else {
        "execution_error"
    };
    ToolFailureDetail {
        error_kind: error_kind.to_owned(),
        exit_code,
        http_status,
        errno,
        hook_event,
        approval_by,
    }
}
