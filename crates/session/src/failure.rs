//! What a failed run tells the user.

use fl_base::error::{Limit, MissingKey};
use fl_base::{Error, codes};
use fl_events::event::ErrorEvent;
use fl_events::{Event, EventKind};
use fl_prompt::goal::{RetryPolicy, RetryPolicyOptions};
use fl_proto::str_enum;
use fl_provider_wire::{Origin, ProviderError};

/// Eight attempts with waits from 1 s to 30 s ride out about two minutes without a network. A limit
/// waits for its reset instead and does not count.
pub(crate) fn session_retry_policy() -> RetryPolicy {
    RetryPolicy::new(RetryPolicyOptions {
        max_attempts: 8,
        base_delay_ms: 1_000,
        circuit_breaker_threshold: 9,
        ..RetryPolicyOptions::default()
    })
}

str_enum!(
    /// Failures of the system that people look up by name.
    OsFailure {
        Missing = "ENOENT", Denied = "EACCES", Exists = "EEXIST", Full = "ENOSPC",
        ReadOnly = "EROFS", Refused = "ECONNREFUSED", Reset = "ECONNRESET", TimedOut = "ETIMEDOUT",
        BrokenPipe = "EPIPE", Busy = "EBUSY", Other = "EIO",
    }
);

fn os_failure(error: &std::io::Error) -> OsFailure {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => OsFailure::Missing,
        ErrorKind::PermissionDenied => OsFailure::Denied,
        ErrorKind::AlreadyExists => OsFailure::Exists,
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => OsFailure::Full,
        ErrorKind::ReadOnlyFilesystem => OsFailure::ReadOnly,
        ErrorKind::ConnectionRefused => OsFailure::Refused,
        ErrorKind::ConnectionReset => OsFailure::Reset,
        ErrorKind::TimedOut => OsFailure::TimedOut,
        ErrorKind::BrokenPipe => OsFailure::BrokenPipe,
        ErrorKind::ResourceBusy => OsFailure::Busy,
        _ => OsFailure::Other,
    }
}

fn reason(error: &Error, provider: Option<&ProviderError>) -> Option<String> {
    if error.detail::<MissingKey>().is_some() {
        return Some("missing_api_key".to_owned());
    }
    if let Some(limit) = error.detail::<Limit>() {
        return Some(format!("limit_{}", limit_name(limit)));
    }
    if let Some(provider) = provider {
        let named = match provider.origin {
            Origin::Failover(kind) => Some(format!("provider_{}", kind.as_str())),
            Origin::Response(kind) => Some(match &provider.response {
                Some(response) => format!("stream_{}", response.outcome.as_str()),
                None => format!("stream_{}", kind.as_str()),
            }),
            Origin::Stream(kind) => Some(format!("stream_{}", kind.as_str())),
            Origin::Transport(reason) => Some(format!("transport_{}", reason.as_str())),
            Origin::Output(_) => None,
        };
        if named.is_some() {
            return named;
        }
    }
    if let Some(io) = error.io_error() {
        return Some(format!("os_{}", os_failure(io).as_str()));
    }
    (error.code != codes::INTERNAL).then(|| error.code.to_string())
}

fn limit_name(limit: &Limit) -> String {
    match serde_json::to_value(limit.kind) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

/// The error with what stands behind it: a limit that ends a run stands in front of the refusal
/// that the provider sent.
fn chain(error: &Error) -> impl Iterator<Item = &Error> {
    std::iter::successors(Some(error), |error| {
        std::error::Error::source(*error)?.downcast_ref()
    })
}

/// The error event of a failed run; a limit of a provider carries its kind and reset time.
pub fn failure_event(session_id: &str, error: &Error) -> Event {
    let provider = ProviderError::of(error);
    let limit = error.detail::<Limit>();
    // A defect or a failure of the system has no code a person could look up.
    let unnamed = error.code == codes::INTERNAL || error.io_error().is_some();
    let code = if unnamed {
        codes::PROVIDER_FAILED
    } else {
        error.code
    };
    Event::new(
        session_id,
        EventKind::Error(Box::new(ErrorEvent {
            code: code.to_string(),
            message: error.message.clone(),
            reason: reason(error, provider),
            status: chain(error).find_map(Error::status).map(i64::from),
            provider_code: chain(error)
                .filter_map(ProviderError::of)
                .filter_map(|provider| provider.provider_code.clone())
                .find(|code| !code.is_empty()),
            limit: limit.map(|limit| limit.kind),
            reset_at: limit.and_then(|limit| limit.reset_at),
        })),
    )
}
