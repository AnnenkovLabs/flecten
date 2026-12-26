//! Subscription usage windows from response headers. Only explicit protocol signals set a window:
//! Anthropic unified headers and Codex usage headers.

use fl_base::error::LimitKind;
use reqwest::header::HeaderMap;

use crate::number::{epoch, number, seconds_ms};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WindowLimit {
    pub limited: bool,
    pub kind: LimitKind,
    pub reset_at: Option<i64>,
}

/// The trimmed text of a header.
pub(crate) fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok().map(str::trim)
}

fn header_number(headers: &HeaderMap, name: &str) -> Option<f64> {
    number(header(headers, name)?)
}

/// The window that the headers of an answer report, if they do.
pub(crate) fn window_limit(headers: &HeaderMap, now: i64) -> Option<WindowLimit> {
    unified_limit(headers).or_else(|| codex_limit(headers, now))
}

/// Claude subscription windows: `anthropic-ratelimit-unified-*` headers.
fn unified_limit(headers: &HeaderMap) -> Option<WindowLimit> {
    let text = |name: &str| {
        let name = format!("anthropic-ratelimit-unified-{name}");
        header(headers, &name).map(str::to_ascii_lowercase)
    };
    let status = text("status")?;
    let rejected = |name: &str| text(name).as_deref() == Some("rejected");
    let kind = match text("representative-claim").as_deref() {
        Some("five_hour") => LimitKind::FiveHour,
        Some(claim) if claim.starts_with("seven_day") => LimitKind::Weekly,
        _ if rejected("7d-status") && !rejected("5h-status") => LimitKind::Weekly,
        _ => LimitKind::FiveHour,
    };
    let window = if kind == LimitKind::Weekly {
        "7d-reset"
    } else {
        "5h-reset"
    };
    let reset = |name: &str| number(&text(name)?);
    Some(WindowLimit {
        limited: status == "rejected",
        kind,
        reset_at: reset("reset").or_else(|| reset(window)).and_then(epoch),
    })
}

/// ChatGPT plan windows: `x-codex-primary-*` and `x-codex-secondary-*` headers. The first full
/// window counts, else the first one that is reported.
fn codex_limit(headers: &HeaderMap, now: i64) -> Option<WindowLimit> {
    let windows = ["primary", "secondary"].map(|window| {
        let value = |name: &str| header_number(headers, &format!("x-codex-{window}-{name}"));
        let used = value("used-percent")?;
        let reset_at = match value("reset-at") {
            Some(at) => epoch(at),
            None => value("reset-after-seconds").map(|after| now.saturating_add(seconds_ms(after))),
        };
        let kind = match value("window-minutes") {
            Some(minutes) if minutes >= 1440.0 => LimitKind::Weekly,
            Some(minutes) if minutes < 60.0 => LimitKind::Rate,
            _ => LimitKind::FiveHour,
        };
        Some(WindowLimit {
            limited: used >= 100.0,
            kind,
            reset_at,
        })
    });
    let mut reported = windows.into_iter().flatten();
    let first = reported.next()?;
    Some(if first.limited {
        first
    } else {
        reported.find(|window| window.limited).unwrap_or(first)
    })
}
