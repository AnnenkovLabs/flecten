//! The usage windows of a plan, from response headers and from the usage answer.

use fl_base::error::LimitKind;
use fl_base::{Error, Result};
use fl_proto::chatgpt::ChatGptWindow;
use fl_provider_wire::HeaderMap;
use serde::Deserialize;
use serde_json::Value;

/// What is known about the limits of one account.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AccountLimit {
    pub windows: Vec<ChatGptWindow>,
    /// Until when (epoch milliseconds) the account is out of usage, and of which kind.
    pub limited: Option<(f64, LimitKind)>,
}

/// A window of a day or more is the weekly one.
pub fn window_kind(minutes: u64) -> LimitKind {
    if minutes >= 1_440 {
        LimitKind::Weekly
    } else {
        LimitKind::FiveHour
    }
}

fn window(used: f64, minutes: u64, reset_at: Option<f64>) -> ChatGptWindow {
    ChatGptWindow {
        minutes,
        used_percent: used.clamp(0.0, 100.0),
        reset_at,
    }
}

/// The windows in the `x-codex-primary-*` and `x-codex-secondary-*` headers, shortest first.
pub fn windows_from_headers(headers: &HeaderMap) -> Vec<ChatGptWindow> {
    let number = |name: String| -> Option<f64> {
        let value = headers.get(name.as_str())?.to_str().ok()?;
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    };
    let mut windows: Vec<ChatGptWindow> = ["primary", "secondary"]
        .into_iter()
        .filter_map(|which| {
            let used = number(format!("x-codex-{which}-used-percent"))?;
            let minutes = number(format!("x-codex-{which}-window-minutes"))
                .unwrap_or_default()
                .round();
            let reset = number(format!("x-codex-{which}-reset-at"));
            (minutes > 0.0).then(|| {
                let reset = reset.filter(|at| *at != 0.0).map(|at| at * 1_000.0);
                window(used, minutes as u64, reset)
            })
        })
        .collect();
    windows.sort_by_key(|window| window.minutes);
    windows
}

#[derive(Deserialize)]
struct UsageWindow {
    used_percent: f64,
    limit_window_seconds: f64,
    reset_after_seconds: Option<f64>,
    reset_at: Option<f64>,
}

#[derive(Deserialize)]
struct RateLimit {
    allowed: Option<bool>,
    limit_reached: Option<bool>,
    primary_window: Option<UsageWindow>,
    secondary_window: Option<UsageWindow>,
}

#[derive(Deserialize)]
struct Usage {
    rate_limit: Option<RateLimit>,
}

/// The `wham/usage` answer as windows, plus the limit it says is in force.
pub fn read_usage_limit(payload: &Value, now: i64) -> Result<Option<AccountLimit>> {
    let invalid = || Error::invalid("ChatGPT sent an unreadable usage answer.");
    let usage = Usage::deserialize(payload).map_err(|_| invalid())?;
    let Some(limit) = usage.rate_limit else {
        return Ok(None);
    };
    let mut windows = Vec::new();
    for entry in [limit.primary_window, limit.secondary_window]
        .into_iter()
        .flatten()
    {
        if entry.limit_window_seconds <= 0.0 {
            return Err(invalid());
        }
        let reset_at = match entry.reset_at.filter(|at| *at != 0.0) {
            Some(at) => Some(at * 1_000.0),
            None => entry
                .reset_after_seconds
                .map(|after| now as f64 + after * 1_000.0),
        };
        let minutes = (entry.limit_window_seconds / 60.0).round().max(1.0);
        windows.push(window(entry.used_percent, minutes as u64, reset_at));
    }
    windows.sort_by_key(|window| window.minutes);
    if limit.limit_reached != Some(true) && limit.allowed != Some(false) {
        return Ok(Some(AccountLimit {
            windows,
            limited: None,
        }));
    }
    // The account is free again when the last of its full windows resets.
    let full = windows
        .iter()
        .filter(|window| window.used_percent >= 100.0)
        .rev()
        .max_by(|a, b| {
            let at = |w: &ChatGptWindow| w.reset_at.unwrap_or_default();
            at(a).total_cmp(&at(b))
        });
    let until = full
        .and_then(|window| window.reset_at)
        .unwrap_or(now as f64 + 3_600_000.0);
    let kind = window_kind(full.map_or(0, |window| window.minutes));
    Ok(Some(AccountLimit {
        limited: Some((until, kind)),
        windows,
    }))
}
