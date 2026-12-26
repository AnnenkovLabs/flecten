//! What kind of failure an error is, whichever step made it.

use fl_base::Error;
use fl_base::error::{LimitKind, codes};

use crate::error::{FailureKind, Origin, ProviderError, TransportReason, is_context_code};

const QUOTA_CODES: [&str; 12] = [
    "model_quota_exhausted",
    "insufficient_quota",
    "insufficient_credits",
    "quota_exceeded",
    "quota_5h",
    "billing_error",
    "billing_hard_limit_reached",
    "billing_not_active",
    "payment_required",
    "usage_limit_reached",
    "usage_limit_exceeded",
    "resource_exhausted",
];

const AUTH_CODES: [&str; 4] = [
    "authentication_error",
    "permission_error",
    "unauthenticated",
    "permission_denied",
];

/// A used up allowance. Waiting some seconds does not bring it back.
pub(crate) fn is_quota_code(code: &str) -> bool {
    // Google also says `resource_exhausted` for too many requests in a minute.
    code != "resource_exhausted" && QUOTA_CODES.contains(&code)
}

fn kind_of_code(code: &str) -> Option<FailureKind> {
    match code {
        _ if is_context_code(code) => Some(FailureKind::Context),
        _ if QUOTA_CODES.contains(&code) => Some(FailureKind::Quota),
        _ if AUTH_CODES.contains(&code) => Some(FailureKind::Auth),
        _ => None,
    }
}

/// The kind of a failure: the provider's own code first, then its limit, its status or the step
/// that failed.
pub fn failure_kind(error: &Error) -> FailureKind {
    let Some(detail) = ProviderError::of(error) else {
        return match error.code {
            codes::CONTEXT_OVERFLOW => FailureKind::Context,
            codes::CANCELLED => FailureKind::Aborted,
            codes::TIMEOUT => FailureKind::Timeout,
            codes::INVALID_INPUT => FailureKind::Invalid,
            _ => error
                .status()
                .map_or(FailureKind::Unknown, FailureKind::of_status),
        };
    };
    let by_code = detail.provider_code.as_deref().and_then(kind_of_code);
    match detail.origin {
        Origin::Failover(kind) => kind,
        Origin::Transport(TransportReason::Http) => match (by_code, detail.limit_kind) {
            (Some(FailureKind::Context), _) => FailureKind::Context,
            (_, Some(LimitKind::Rate)) => FailureKind::RateLimit,
            (_, Some(_)) => FailureKind::Quota,
            (by_code, None) => by_code.unwrap_or_else(|| detail.step_kind()),
        },
        Origin::Transport(_) | Origin::Output(_) => detail.step_kind(),
        Origin::Stream(_) | Origin::Response(_) => {
            by_code.unwrap_or_else(|| match detail.step_kind() {
                _ if detail.limit_kind == Some(LimitKind::Billing) => FailureKind::Quota,
                FailureKind::BadRequest => FailureKind::Invalid,
                FailureKind::Unknown if detail.provider_code.is_some() => FailureKind::Invalid,
                kind => kind,
            })
        }
    }
}

/// The error as failover reports it: the kind is settled and everything else is kept.
pub fn provider_failure(error: Error) -> Error {
    let kind = failure_kind(&error);
    let origin = Origin::Failover(kind);
    let detail = match ProviderError::of(&error) {
        Some(ProviderError {
            origin: Origin::Failover(_),
            ..
        }) => return error,
        Some(detail) => {
            let is_transport = matches!(detail.origin, Origin::Transport(_));
            let retryable = detail.retryable && (!is_transport || kind.is_retryable());
            ProviderError {
                origin,
                retryable,
                ..detail.clone()
            }
        }
        None => ProviderError {
            status: error.status(),
            ..ProviderError::new(origin)
        },
    };
    detail.error(error.message.clone()).with_source(error)
}
