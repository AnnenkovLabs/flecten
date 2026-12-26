//! Numbers, dates and durations as providers write them in headers and bodies.

use std::time::Duration;

use fl_base::strings::trim;
use fl_base::time::{epoch_ms, parse_iso};

/// Larger numbers are moments, not durations: seconds since 1970, in 2001.
const FIRST_EPOCH_SECOND: f64 = 1_000_000_000.0;

/// A finite number, or nothing.
pub(crate) fn number(text: &str) -> Option<f64> {
    trim(text)
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Seconds as whole milliseconds.
pub(crate) fn seconds_ms(seconds: f64) -> i64 {
    (seconds * 1000.0).round() as i64
}

/// A moment in seconds or milliseconds since 1970, as milliseconds.
pub(crate) fn epoch(value: f64) -> Option<i64> {
    if value < FIRST_EPOCH_SECOND {
        return None;
    }
    let is_milliseconds = value >= FIRST_EPOCH_SECOND * 1000.0;
    Some(if is_milliseconds {
        value.round() as i64
    } else {
        seconds_ms(value)
    })
}

/// The moment of an HTTP date or an ISO timestamp.
pub(crate) fn date(text: &str) -> Option<i64> {
    let text = trim(text);
    httpdate::parse_http_date(text)
        .map(epoch_ms)
        .ok()
        .or_else(|| parse_iso(text))
}

/// A duration with units, for example `1h2m3.5s` or `250ms`, in milliseconds.
pub(crate) fn duration_ms(text: &str) -> Option<i64> {
    let mut rest = trim(text);
    let mut total = 0.0;
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let digits = rest.find(|char: char| !char.is_ascii_digit() && char != '.')?;
        let (amount, tail) = rest.split_at(digits);
        let letters = tail
            .find(|char: char| !char.is_ascii_lowercase())
            .unwrap_or(tail.len());
        let (unit, tail) = tail.split_at(letters);
        let factor = match unit {
            "ms" => 1.0,
            "s" => 1000.0,
            "m" => 60_000.0,
            "h" => 3_600_000.0,
            "d" => 86_400_000.0,
            _ => return None,
        };
        total += amount.parse::<f64>().ok()? * factor;
        rest = tail;
    }
    Some(total.round() as i64)
}

/// How long a `retry-after` header asks to wait: seconds, or a date that is compared with `now`.
pub fn parse_retry_after(value: &str, now: i64) -> Option<Duration> {
    let ms = match number(value) {
        Some(seconds) if seconds >= 0.0 => seconds_ms(seconds),
        _ => date(value)?.saturating_sub(now),
    };
    Some(millis(ms))
}

/// A duration of so many milliseconds; a negative one is over.
pub(crate) fn millis(ms: i64) -> Duration {
    Duration::from_millis(u64::try_from(ms).unwrap_or(0))
}
