//! Limits inside the error object of a body.

use fl_base::error::LimitKind;
use fl_base::json::JsonObject;
use fl_base::strings::trim;
use serde_json::Value;

use crate::number::{date, duration_ms, epoch, number, seconds_ms};

const LIMITED_MARKERS: [&str; 12] = [
    "rate_limit",
    "rate_limit_error",
    "rate_limit_exceeded",
    "rate_limited",
    "upstream_rate_limited",
    "requests_per_minute_exceeded",
    "too_many_requests",
    "resource_exhausted",
    "overloaded",
    "overloaded_error",
    "service_unavailable",
    "capacity_exceeded",
];

/// Usage windows of a ChatGPT subscription.
const USAGE_MARKERS: [&str; 2] = ["usage_limit_reached", "usage_limit_exceeded"];

/// Money, not time: the request fails until the balance or the plan changes.
const BILLING_MARKERS: [&str; 8] = [
    "insufficient_quota",
    "billing_error",
    "billing_hard_limit_reached",
    "billing_not_active",
    "payment_required",
    "insufficient_credits",
    "usage_not_included",
    "credit_balance_exhausted",
];

/// An allowance that is used up. Without a reset time nobody can wait for it.
const MODEL_QUOTA_MARKERS: [&str; 2] = ["model_quota_exhausted", "quota_exceeded"];
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Debug)]
pub(crate) struct BodyLimit {
    pub limited: bool,
    pub kind: Option<LimitKind>,
    pub reset_at: Option<i64>,
}

/// The `error` object of a body, or the body itself when it is the error. The OpenAI endpoint of
/// Google puts the body into a list.
pub(crate) fn error_object(body: &Value) -> Option<&JsonObject> {
    let body = match body {
        Value::Array(list) => list.first()?.as_object()?,
        body => body.as_object()?,
    };
    Some(body.get("error").and_then(Value::as_object).unwrap_or(body))
}

/// The text of a key, trimmed and in lowercase.
pub(crate) fn marker(error: &JsonObject, key: &str) -> Option<String> {
    let text = trim(error.get(key)?.as_str()?);
    (!text.is_empty()).then(|| text.to_lowercase())
}

/// The provider's own error code, such as `context_length_exceeded` or `overloaded_error`.
pub fn provider_error_code(body: &Value) -> Option<String> {
    let error = error_object(body)?;
    marker(error, "code").or_else(|| marker(error, "type"))
}

pub(crate) fn body_limit(body: &Value, now: i64) -> Option<BodyLimit> {
    let error = error_object(body)?;
    let markers: Vec<String> = ["code", "type", "status", "reason"]
        .iter()
        .filter_map(|key| marker(error, key))
        .collect();
    let has = |known: &[&str]| {
        markers
            .iter()
            .any(|marker| known.contains(&marker.as_str()))
    };
    let model_quota = has(&MODEL_QUOTA_MARKERS);
    let billing = has(&BILLING_MARKERS);
    let usage = has(&USAGE_MARKERS);
    let limited = model_quota || billing || usage || has(&LIMITED_MARKERS);
    let reset_at = reset_from_body(error, now);
    if !limited && reset_at.is_none() {
        return None;
    }
    let kind = if model_quota {
        Some(LimitKind::ModelQuota)
    } else if billing {
        Some(LimitKind::Billing)
    } else if usage {
        let is_far = reset_at.is_some_and(|at| at - now > DAY_MS);
        Some(if is_far {
            LimitKind::Weekly
        } else {
            LimitKind::FiveHour
        })
    } else {
        None
    };
    Some(BodyLimit {
        limited,
        kind,
        reset_at,
    })
}

/// The first of the known fields that can be read.
fn reset_from_body(error: &JsonObject, now: i64) -> Option<i64> {
    let resets_in = error.get("resets_in_seconds").and_then(Value::as_f64);
    if let Some(seconds) = resets_in.filter(|seconds| *seconds >= 0.0) {
        return Some(now.saturating_add(seconds_ms(seconds)));
    }
    let mut candidates: Vec<Option<&Value>> =
        ["retry_after", "retryAfter", "reset_at", "resets_at"]
            .map(|key| error.get(key))
            .into();
    let details = error
        .get("details")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for detail in details.filter_map(Value::as_object) {
        candidates.extend(["retryDelay", "retry_after", "reset_at"].map(|key| detail.get(key)));
        if let Some(metadata) = detail.get("metadata").and_then(Value::as_object) {
            candidates.extend(["retry_after", "reset_at"].map(|key| metadata.get(key)));
        }
    }
    candidates
        .into_iter()
        .flatten()
        .find_map(|value| moment(value, now))
}

/// A wait in seconds, a duration with units, or a moment.
fn moment(value: &Value, now: i64) -> Option<i64> {
    let amount = match value {
        Value::Number(amount) => amount.as_f64(),
        Value::String(text) => number(text),
        _ => None,
    };
    if let Some(amount) = amount {
        return match epoch(amount) {
            Some(at) => Some(at.max(now)),
            None => (amount >= 0.0).then(|| now.saturating_add(seconds_ms(amount))),
        };
    }
    let text = value.as_str()?;
    match duration_ms(text) {
        Some(wait) => Some(now.saturating_add(wait)),
        None => date(text).map(|at| at.max(now)),
    }
}
