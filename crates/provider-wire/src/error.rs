//! What a failed provider request leaves for decisions.

use std::time::Duration;

use fl_base::error::{Code, Error, LimitKind, Retry, codes};
use fl_events::provider::ProviderResponse;
use fl_proto::str_enum;
use serde_json::json;

use crate::output_issue::OutputIssue;

str_enum!(
    /// Where a request failed on its way.
    TransportReason { Proxy = "proxy", Timeout = "timeout", Network = "network", Http = "http" }
);

str_enum!(
    /// What kind of failure it was, for retries and for the way to another model.
    FailureKind {
        RateLimit = "rate_limit",
        Quota = "quota",
        Auth = "auth",
        Context = "context",
        Server = "server",
        Network = "network",
        Timeout = "timeout",
        Aborted = "aborted",
        Proxy = "proxy",
        Invalid = "invalid",
        BadRequest = "bad_request",
        Unknown = "unknown",
    }
);

impl FailureKind {
    /// Whether the same request can succeed a moment later.
    pub fn is_retryable(self) -> bool {
        matches!(
            self,
            Self::RateLimit | Self::Server | Self::Network | Self::Timeout
        )
    }

    pub(crate) fn of_status(status: u16) -> Self {
        match status {
            402 => Self::Quota,
            413 => Self::Context,
            401 | 403 => Self::Auth,
            429 => Self::RateLimit,
            408 => Self::Timeout,
            409 | 425 | 500..=599 => Self::Server,
            400 | 404 | 422 => Self::Invalid,
            _ => Self::Unknown,
        }
    }
}

/// Which step made the error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The request itself: no connection, no answer in time, or a refusal with an HTTP status.
    Transport(TransportReason),
    /// The answer broke off, or carried an error.
    Stream(FailureKind),
    /// The answer broke the rules of its protocol; `ProviderError::response` has the receipt.
    Response(FailureKind),
    /// The verdict after every fallback was tried.
    Failover(FailureKind),
    /// The model wrote something that cannot be used. It can correct itself.
    Output(OutputIssue),
}

/// The detail of every error of this crate; `ProviderError::of` reads it. Set what is known and
/// call `error`: `ProviderError { status: Some(429), ..ProviderError::new(origin) }.error("...")`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderError {
    pub origin: Origin,
    /// HTTP status, or the status inside an error of a stream.
    pub status: Option<u16>,
    pub retryable: bool,
    pub retry_after: Option<Duration>,
    /// Which limit was reported. A long one is waited for until `reset_at`, not retried.
    pub limit_kind: Option<LimitKind>,
    /// When the limit ends, in epoch milliseconds.
    pub reset_at: Option<i64>,
    /// The provider's own error code, for example `context_length_exceeded`.
    pub provider_code: Option<String>,
    pub response: Option<Box<ProviderResponse>>,
    /// The start of a refusal's body without secrets.
    pub body: String,
    /// False when nothing was sent, so nothing can have been billed.
    pub requested: bool,
}

/// The longest wait inside a request.
pub(crate) const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

/// The code for a prompt that is too long, also where a provider has none of its own.
pub(crate) const CONTEXT_LENGTH_EXCEEDED: &str = "context_length_exceeded";

/// Codes of providers for a request that does not fit into the context window.
const CONTEXT_CODES: [&str; 6] = [
    CONTEXT_LENGTH_EXCEEDED,
    "context_window_exceeded",
    "token_limit_exceeded",
    "max_tokens_exceeded",
    "request_too_large",
    "string_above_max_length",
];

pub(crate) fn is_context_code(code: &str) -> bool {
    CONTEXT_CODES.contains(&code)
}

impl ProviderError {
    pub fn new(origin: Origin) -> Self {
        let retryable = match origin {
            Origin::Stream(kind) | Origin::Response(kind) | Origin::Failover(kind) => {
                kind.is_retryable()
            }
            Origin::Transport(_) | Origin::Output(_) => false,
        };
        Self {
            origin,
            status: None,
            retryable,
            retry_after: None,
            limit_kind: None,
            reset_at: None,
            provider_code: None,
            response: None,
            body: String::new(),
            requested: true,
        }
    }

    /// The detail of `error`, if a provider request made it.
    pub fn of(error: &Error) -> Option<&Self> {
        error.detail()
    }

    /// The error with this detail. Its code, status and retry follow from the facts.
    pub fn error(mut self, message: impl Into<String>) -> Error {
        // Waiting does not fill an empty balance.
        self.retryable &= self.limit_kind != Some(LimitKind::Billing);
        let retry = Retry {
            allowed: self.retryable,
            after: self.retry_after,
        };
        let error = Error::new(self.code(), message).with_retry(retry);
        let error = match self.status {
            Some(status) => error.with_status(status),
            None => error,
        };
        let error = match &self.response {
            Some(response) => error.with_data(json!({ "response": response })),
            None => error,
        };
        error.with_detail(self)
    }

    /// The kind that the step itself reports, before the code of the provider is considered.
    pub(crate) fn step_kind(&self) -> FailureKind {
        match self.origin {
            Origin::Transport(TransportReason::Proxy) => FailureKind::Proxy,
            Origin::Transport(TransportReason::Timeout) => FailureKind::Timeout,
            Origin::Transport(TransportReason::Network) => FailureKind::Network,
            Origin::Transport(TransportReason::Http) => self
                .status
                .map_or(FailureKind::Unknown, FailureKind::of_status),
            Origin::Stream(kind) | Origin::Response(kind) | Origin::Failover(kind) => kind,
            Origin::Output(_) => FailureKind::Unknown,
        }
    }

    /// A limit that lasts too long to wait for inside a request. Whoever holds the request waits
    /// for `reset_at` with a visible countdown, or asks another model.
    pub(crate) fn waits_long(&self) -> bool {
        match self.limit_kind {
            None => false,
            Some(LimitKind::Rate) => self.retry_after.is_some_and(|wait| wait > MAX_RETRY_AFTER),
            Some(_) => true,
        }
    }

    fn code(&self) -> Code {
        if self.provider_code.as_deref().is_some_and(is_context_code) {
            return codes::CONTEXT_OVERFLOW;
        }
        match self.origin {
            Origin::Failover(FailureKind::Context) => codes::CONTEXT_OVERFLOW,
            Origin::Failover(FailureKind::Aborted) => codes::CANCELLED,
            Origin::Failover(FailureKind::Invalid | FailureKind::Proxy) => codes::INVALID_INPUT,
            _ => codes::PROVIDER_FAILED,
        }
    }
}
