//! Local calendar arithmetic. Moments are epoch milliseconds.

use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

/// One minute in milliseconds.
pub const MINUTE: i64 = 60_000;
/// One day in milliseconds.
pub const DAY: i64 = 1440 * MINUTE;
/// The usual length limit of an id made from a title.
pub const IDENTIFIER_MAX: usize = 40;

pub(crate) fn local(at: i64) -> Zoned {
    Timestamp::from_millisecond(at)
        .unwrap_or_default()
        .to_zoned(TimeZone::system())
}

fn moment(time: DateTime) -> Option<i64> {
    let zoned = time.to_zoned(TimeZone::system()).ok()?;
    Some(zoned.timestamp().as_millisecond())
}

/// The moment of an ISO date or date and time; without a zone it is the person's.
pub fn local_timestamp(value: &str) -> Option<i64> {
    if let Ok(moment) = value.parse::<Timestamp>() {
        return Some(moment.as_millisecond());
    }
    moment(value.parse::<DateTime>().ok()?)
}

/// The same wall-clock time `days` calendar days later.
pub(crate) fn add_days(at: &Zoned, days: i64) -> Zoned {
    let date = at
        .date()
        .checked_add(jiff::Span::new().days(days))
        .unwrap_or(at.date());
    date.to_datetime(at.time())
        .to_zoned(at.time_zone().clone())
        .unwrap_or_else(|_| at.clone())
}

pub(crate) fn noon(at: &Zoned) -> Zoned {
    at.date()
        .to_datetime(Time::constant(12, 0, 0, 0))
        .to_zoned(at.time_zone().clone())
        .unwrap_or_else(|_| at.clone())
}

pub(crate) fn millis(at: &Zoned) -> i64 {
    at.timestamp().as_millisecond()
}

/// Minutes after local midnight.
pub(crate) fn clock_minutes(at: i64) -> i64 {
    let time = local(at);
    i64::from(time.hour()) * 60 + i64::from(time.minute())
}

/// Local `HH:MM`.
pub(crate) fn clock(at: i64) -> String {
    let time = local(at);
    format!("{:02}:{:02}", time.hour(), time.minute())
}
