//! Which failed calls are worth another attempt, and when.

use std::time::Duration;

use fl_base::Error;
use fl_base::error::codes;
use fl_events::ToolResult;
use fl_ports::{ToolFailureKind, tool_failure_kind};
use serde_json::Value;

/// Attempts of a tool that changes nothing. A mutating one runs once.
pub(crate) const ATTEMPTS: usize = 3;
const BASE_MS: f64 = 50.0;
const MAX_MS: f64 = 400.0;
const JITTER_RATIO: f64 = 0.25;

/// Exponential, jittered and bounded; `random` is in `0..=1`.
pub fn tool_retry_delay(attempt: usize, random: f64) -> Duration {
    let exponent = attempt.saturating_sub(1).min(30) as i32;
    let base = MAX_MS.min(BASE_MS * 2f64.powi(exponent));
    let jitter = base * JITTER_RATIO * random.clamp(0.0, 1.0);
    Duration::from_millis(MAX_MS.min((base + jitter).round()) as u64)
}

/// The wait a result names before the next attempt, as after `Retry-After`; at most 10 seconds.
pub(crate) fn asked_delay(result: &ToolResult) -> Duration {
    let asked = result
        .data
        .as_ref()
        .and_then(|data| data.get("retryAfterMs"));
    Duration::from_millis(asked.and_then(Value::as_u64).unwrap_or(0).min(10_000))
}

pub(crate) fn random() -> f64 {
    let bytes: [u8; 4] = fl_base::hash::random_bytes();
    f64::from(u32::from_le_bytes(bytes)) / f64::from(u32::MAX)
}

/// The `errorCode` of a system error, by the names the old runtime used.
fn errno_name(error: &Error) -> Option<&'static str> {
    use std::io::ErrorKind as Io;
    Some(match error.io_error()?.kind() {
        Io::ConnectionReset => "ECONNRESET",
        Io::ConnectionRefused => "ECONNREFUSED",
        Io::ConnectionAborted => "ECONNABORTED",
        Io::BrokenPipe => "EPIPE",
        Io::HostUnreachable => "EHOSTUNREACH",
        Io::NetworkUnreachable => "ENETUNREACH",
        Io::NotFound => "ENOENT",
        Io::PermissionDenied => "EACCES",
        Io::AlreadyExists => "EEXIST",
        Io::IsADirectory => "EISDIR",
        Io::NotADirectory => "ENOTDIR",
        Io::StorageFull => "ENOSPC",
        Io::TimedOut => "ETIMEDOUT",
        _ => return None,
    })
}

const TRANSIENT_CODES: [&str; 6] = [
    "ECONNRESET",
    "ECONNREFUSED",
    "ECONNABORTED",
    "EPIPE",
    "EHOSTUNREACH",
    "ENETUNREACH",
];

/// The code of a subsystem, such as `unknown_sandbox`. Those of any failed input or file say nothing
/// that the message does not.
fn own_code(error: &Error) -> Option<&'static str> {
    let common = matches!(
        error.code,
        codes::INVALID_INPUT
            | codes::INVALID_JSON
            | codes::TOO_LARGE
            | codes::NOT_A_FILE
            | codes::NOT_FOUND
            | codes::ALREADY_EXISTS
            | codes::PERMISSION_DENIED
            | codes::FILE_LOCKED
            | codes::TIMEOUT
            | codes::CANCELLED
            | codes::IO
            | codes::INTERNAL
    );
    (!common).then(|| error.code.as_str())
}

/// The result of a tool that returned an error.
pub(crate) fn thrown(error: &Error) -> ToolResult {
    let code = errno_name(error).or_else(|| own_code(error));
    let kind = tool_failure_kind(error).or_else(|| {
        code.is_some_and(|code| TRANSIENT_CODES.contains(&code))
            .then_some(ToolFailureKind::Transient)
    });
    let mut data = serde_json::Map::new();
    if let Some(kind) = kind {
        data.insert("errorKind".into(), kind.as_str().into());
    }
    if let Some(code) = code {
        data.insert("errorCode".into(), code.into());
    }
    ToolResult {
        error: Some(error.message.clone()),
        data: (!data.is_empty()).then_some(Value::Object(data)),
        ..ToolResult::default()
    }
}

fn kind_named(value: Option<&Value>) -> Option<ToolFailureKind> {
    fl_base::json::from_value(value?.clone()).ok()
}

pub(crate) fn result_failure_kind(result: &ToolResult) -> Option<ToolFailureKind> {
    let data = result.data.as_ref().filter(|_| !result.ok)?.as_object()?;
    if let Some(kind) = kind_named(data.get("errorKind")).or_else(|| kind_named(data.get("kind"))) {
        return Some(kind);
    }
    if data.get("timedOut") == Some(&Value::Bool(true)) {
        return Some(ToolFailureKind::Timeout);
    }
    if data.get("aborted") == Some(&Value::Bool(true)) {
        return Some(ToolFailureKind::Aborted);
    }
    if matches!(
        data.get("kind").and_then(Value::as_str),
        Some("sandbox" | "approval" | "hook")
    ) {
        return Some(ToolFailureKind::Permission);
    }
    match data.get("status")?.as_f64()? as i64 {
        500..=599 => Some(ToolFailureKind::Transient),
        400..=499 => Some(ToolFailureKind::Client),
        _ => None,
    }
}

pub(crate) fn aborted(output: String) -> ToolResult {
    ToolResult {
        output,
        error: Some("Tool aborted".into()),
        data: Some(serde_json::json!({ "errorKind": "aborted" })),
        ..ToolResult::default()
    }
}
