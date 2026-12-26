//! What kind of failure a request ran into, from the facts its error carries.

use std::io::ErrorKind;

use fl_base::error::{Limit, LimitKind};
use fl_base::{Error, codes};
pub use fl_events::event::RetryFailureKind;

/// What is known about a failed request.
#[derive(Debug, Clone, Default)]
pub struct FailureFacts {
    pub status: Option<u16>,
    pub retry_after_ms: Option<u64>,
    /// When a limit resets, in epoch seconds or milliseconds.
    pub reset_at: Option<i64>,
    pub limit: Option<LimitKind>,
    /// The error code of the provider.
    pub provider_code: Option<String>,
    /// The request was larger than the context window.
    pub overflow: bool,
    /// A kind the caller already knows, by name; `timeout` and `quota` are accepted too.
    pub kind: Option<String>,
    /// The connection failed, timed out or went silent.
    pub network: bool,
    pub message: Option<String>,
}

/// A classified failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryFailure {
    pub kind: RetryFailureKind,
    pub status: Option<u16>,
    pub retry_after_ms: Option<u64>,
    /// Epoch milliseconds.
    pub reset_at: Option<i64>,
    pub message: Option<String>,
}

impl RetryFailure {
    /// A failure of which only the kind is known.
    pub fn of(kind: RetryFailureKind) -> Self {
        Self {
            kind,
            status: None,
            retry_after_ms: None,
            reset_at: None,
            message: None,
        }
    }
}

/// A time given in seconds, as most providers do, becomes milliseconds.
pub(super) fn epoch_millis(at: i64) -> i64 {
    if (1_000_000_000..1_000_000_000_000).contains(&at) {
        at * 1000
    } else {
        at
    }
}

impl From<&Error> for FailureFacts {
    /// Reads the status, the retry delay, the limit and, from the data of the error, `providerCode`,
    /// `kind` and `reason` (`timeout` or `network`).
    fn from(error: &Error) -> Self {
        let text = |key: &str| {
            let value = error.data()?.get(key)?.as_str()?;
            (!value.is_empty()).then(|| value.to_owned())
        };
        let limit = error.detail::<Limit>();
        let network_io = error.io_error().is_some_and(|io| {
            matches!(
                io.kind(),
                ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionRefused
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::TimedOut
            )
        });
        let reason = text("reason");
        Self {
            status: error.status(),
            retry_after_ms: error
                .retry()
                .after
                .map(|after| u64::try_from(after.as_millis()).unwrap_or(u64::MAX)),
            reset_at: limit.and_then(|limit| limit.reset_at),
            limit: limit.map(|limit| limit.kind),
            provider_code: text("providerCode"),
            overflow: error.code == codes::CONTEXT_OVERFLOW,
            kind: text("kind"),
            network: network_io
                || error.code == codes::TIMEOUT
                || matches!(reason.as_deref(), Some("timeout" | "network")),
            message: Some(error.message.clone()),
        }
    }
}

fn provider_code_kind(code: &str) -> Option<RetryFailureKind> {
    use RetryFailureKind as Kind;
    Some(match code.trim().to_lowercase().as_str() {
        "context_length_exceeded"
        | "context_window_exceeded"
        | "token_limit_exceeded"
        | "max_tokens_exceeded"
        | "request_too_large"
        | "string_above_max_length" => Kind::Context,
        "insufficient_quota"
        | "insufficient_credits"
        | "billing_error"
        | "billing_hard_limit_reached"
        | "billing_not_active"
        | "payment_required" => Kind::Billing,
        "authentication_error" | "permission_error" | "unauthenticated" | "permission_denied" => {
            Kind::Auth
        }
        "invalid_request"
        | "invalid_request_error"
        | "invalid_argument"
        | "failed_precondition"
        | "bad_request"
        | "not_found"
        | "not_found_error"
        | "content_policy_violation" => Kind::BadRequest,
        _ => return None,
    })
}

fn limit_kind(limit: LimitKind) -> RetryFailureKind {
    match limit {
        LimitKind::Rate => RetryFailureKind::RateLimit,
        LimitKind::FiveHour => RetryFailureKind::Quota5h,
        LimitKind::Weekly => RetryFailureKind::QuotaWeekly,
        LimitKind::Billing => RetryFailureKind::Billing,
        LimitKind::ModelQuota => RetryFailureKind::ModelQuota,
    }
}

/// Classifies facts: the code of the provider first, then what the transport and the status say.
pub fn classify_facts(facts: &FailureFacts) -> RetryFailure {
    use RetryFailureKind as Kind;
    let limit = facts.limit.map(limit_kind);
    let explicit = facts.kind.as_deref().and_then(|kind| match kind {
        "timeout" => Some(Kind::Network),
        "quota" => Some(limit.unwrap_or(Kind::ModelQuota)),
        name => Kind::ALL.iter().copied().find(|kind| kind.as_str() == name),
    });
    let kind = facts
        .provider_code
        .as_deref()
        .and_then(provider_code_kind)
        .or_else(|| facts.overflow.then_some(Kind::Context))
        .or(explicit)
        .or(limit)
        .or_else(|| facts.network.then_some(Kind::Network))
        .unwrap_or_else(|| match facts.status {
            Some(402) => Kind::Billing,
            Some(429) => Kind::RateLimit,
            Some(401 | 403) => Kind::Auth,
            Some(413) => Kind::Context,
            Some(408) => Kind::Network,
            Some(400 | 404 | 422) => Kind::BadRequest,
            Some(500..=599) => Kind::Server,
            _ if facts.retry_after_ms.is_some() || facts.reset_at.is_some() => Kind::RateLimit,
            _ => Kind::Unknown,
        });
    RetryFailure {
        kind,
        status: facts.status,
        retry_after_ms: facts.retry_after_ms,
        reset_at: facts.reset_at.map(epoch_millis),
        message: facts.message.clone(),
    }
}

/// Classifies the error of a failed request.
pub fn classify_failure(error: &Error) -> RetryFailure {
    classify_facts(&FailureFacts::from(error))
}

impl RetryFailure {
    /// How long the provider asked to wait, counted from `now`.
    pub(super) fn window(&self, now: i64) -> Option<u64> {
        self.retry_after_ms.or_else(|| {
            let reset = epoch_millis(self.reset_at?);
            Some(u64::try_from(reset.saturating_sub(now)).unwrap_or(0))
        })
    }
}
