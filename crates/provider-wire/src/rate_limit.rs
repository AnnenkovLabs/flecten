//! What an answer says about the limits of its provider.

mod body;
mod state;

use std::time::Duration;

use fl_base::error::LimitKind;
use reqwest::header::HeaderMap;
use serde_json::Value;

use crate::limit_windows::{header, window_limit};
use crate::number::{date, duration_ms, epoch, millis, number, parse_retry_after, seconds_ms};

pub use body::provider_error_code;
pub(crate) use body::{error_object, marker};
pub(crate) use state::active_rate_limit;
pub use state::{QuotaScope, clear_provider_rate_limits, rate_limit_delay, record_rate_limit};

/// The limits of a provider at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct RateLimitState {
    pub limited: bool,
    pub kind: Option<LimitKind>,
    pub provider_code: Option<String>,
    /// When the limit ends, in epoch milliseconds.
    pub reset_at: Option<i64>,
    /// From `updated_at` until `reset_at`.
    pub retry_after: Option<Duration>,
    pub status: Option<u16>,
    pub updated_at: i64,
}

const REMAINING_HEADERS: [&str; 5] = [
    "anthropic-ratelimit-requests-remaining",
    "x-ratelimit-remaining-requests",
    "x-ratelimit-remaining",
    "anthropic-ratelimit-tokens-remaining",
    "x-ratelimit-remaining-tokens",
];

const LIMIT_HEADERS: [&str; 5] = [
    "anthropic-ratelimit-requests-limit",
    "x-ratelimit-limit-requests",
    "x-ratelimit-limit",
    "anthropic-ratelimit-tokens-limit",
    "x-ratelimit-limit-tokens",
];

fn first_number(headers: &HeaderMap, names: &[&str]) -> Option<f64> {
    names
        .iter()
        .filter_map(|name| number(header(headers, name)?))
        .find(|value| *value >= 0.0)
}

/// When a new request is welcome: the general headers in the order of their precision.
fn reset_from_headers(headers: &HeaderMap, now: i64) -> Option<i64> {
    let after = |ms: i64| now.saturating_add(ms);
    let text = |name: &str| header(headers, name);
    if let Some(wait) = text("retry-after").and_then(|value| parse_retry_after(value, now)) {
        return Some(after(i64::try_from(wait.as_millis()).unwrap_or(i64::MAX)));
    }
    if let Some(at) = text("anthropic-ratelimit-requests-reset").and_then(date) {
        return Some(at.max(now));
    }
    if let Some(wait) = text("x-ratelimit-reset-requests").and_then(duration_ms) {
        return Some(after(wait));
    }
    let reset = text("x-ratelimit-reset")?;
    match number(reset) {
        Some(value) => match epoch(value) {
            Some(at) => Some(at.max(now)),
            None => (value >= 0.0).then(|| after(seconds_ms(value))),
        },
        None => duration_ms(reset).map(after),
    }
}

/// Reads status, headers and body of an answer. Nothing when none of them says anything about
/// limits.
pub fn parse_rate_limit(
    status: Option<u16>,
    headers: Option<&HeaderMap>,
    body: Option<&Value>,
    now: i64,
) -> Option<RateLimitState> {
    let header_reset = headers.and_then(|headers| reset_from_headers(headers, now));
    let remaining = headers.and_then(|headers| first_number(headers, &REMAINING_HEADERS));
    let budget = headers.and_then(|headers| first_number(headers, &LIMIT_HEADERS));
    let window = headers
        .and_then(|headers| window_limit(headers, now))
        .filter(|w| w.limited);
    let body_limit = body.and_then(|body| body::body_limit(body, now));

    let limited = matches!(status, Some(429 | 402))
        || body_limit.is_some_and(|limit| limit.limited)
        || remaining == Some(0.0)
        || window.is_some();
    let reset_at = window
        .and_then(|window| window.reset_at)
        .or(header_reset)
        .or_else(|| body_limit?.reset_at);
    if !limited && remaining.is_none() && budget.is_none() && reset_at.is_none() {
        return None;
    }
    let kind = body_limit
        .and_then(|limit| limit.kind)
        .or_else(|| (status == Some(402)).then_some(LimitKind::Billing))
        .or_else(|| window.map(|window| window.kind))
        .or_else(|| limited.then_some(LimitKind::Rate));
    Some(RateLimitState {
        limited,
        kind,
        provider_code: body.and_then(provider_error_code),
        reset_at,
        retry_after: reset_at.map(|at| millis(at.saturating_sub(now))),
        status,
        updated_at: now,
    })
}
