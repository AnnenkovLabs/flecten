//! Wall-clock text in the user's zone, and timestamps. Moments are epoch milliseconds.

use std::time::{SystemTime, UNIX_EPOCH};

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

/// Now, in epoch milliseconds.
pub fn now_ms() -> i64 {
    epoch_ms(SystemTime::now())
}

/// A file time or any other system time in epoch milliseconds.
pub fn epoch_ms(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_millis()).map_or(i64::MIN, |ms| -ms),
    }
}

/// Now, as `2026-12-19T01:04:00.000Z`.
pub fn now_iso() -> String {
    iso(now_ms())
}

/// A moment as `Date.toISOString` writes it.
pub fn iso(at: i64) -> String {
    let time = zoned(at, TimeZone::UTC);
    let year = match time.year() {
        year @ 0..=9999 => format!("{year:04}"),
        year => format!("{year:+07}"),
    };
    format!(
        "{year}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        time.month(),
        time.day(),
        time.hour(),
        time.minute(),
        time.second(),
        time.millisecond()
    )
}

/// The moment of an ISO date with time and zone, or of a plain date at midnight UTC.
pub fn parse_iso(text: &str) -> Option<i64> {
    if let Ok(moment) = text.parse::<Timestamp>() {
        return Some(moment.as_millisecond());
    }
    let plain_date = text.len() == 10 && text.is_ascii();
    let date = text.parse::<Date>().ok().filter(|_| plain_date)?;
    Some(
        date.to_zoned(TimeZone::UTC)
            .ok()?
            .timestamp()
            .as_millisecond(),
    )
}

/// `YYYY-MM-DDTHH:MM:SS`, an optional fraction and `Z`: the only form that the schemas accept.
pub fn is_utc_datetime(text: &str) -> bool {
    const SHAPE: &[u8; 19] = b"0000-00-00T00:00:00";
    let Some(body) = text
        .strip_suffix('Z')
        .filter(|body| body.is_ascii() && body.len() >= 19)
    else {
        return false;
    };
    let (seconds, fraction) = body.split_at(19);
    let shaped = seconds.bytes().zip(SHAPE).all(|(byte, shape)| match shape {
        b'0' => byte.is_ascii_digit(),
        _ => byte == *shape,
    });
    let fraction_ok = fraction.is_empty()
        || fraction
            .strip_prefix('.')
            .is_some_and(crate::strings::is_digits);
    // The parser takes a leap second, which no schema does.
    shaped
        && fraction_ok
        && !seconds.ends_with("60")
        && seconds.parse::<jiff::civil::DateTime>().is_ok()
}

/// Calendar day of the user, for example `2026-12-19`.
pub fn local_date(at: i64) -> String {
    day(&local(at))
}

/// Calendar day with its weekday, for example `Saturday, 2026-12-19`.
pub fn local_day(at: i64) -> String {
    let time = local(at);
    let name = match time.weekday() {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    };
    format!("{name}, {}", day(&time))
}

/// Day and time to the minute, for example `2026-12-19 01:04`.
pub fn local_date_time(at: i64) -> String {
    let time = local(at);
    format!("{} {}", day(&time), minute(&time))
}

/// The local time of day, to the second.
pub fn local_clock(at: i64) -> String {
    let time = local(at);
    format!("{}:{:02}", minute(&time), time.second())
}

fn day(time: &Zoned) -> String {
    format!("{:04}-{:02}-{:02}", time.year(), time.month(), time.day())
}

fn minute(time: &Zoned) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

/// Zone name with the offset in force at that moment, for example `Europe/Kyiv (UTC+02:00)`.
pub fn time_zone_label(at: i64) -> String {
    zone_label(&local(at))
}

/// The IANA name of the user's zone, or `UTC` when the system does not tell.
pub fn time_zone_name() -> String {
    zone_name(&TimeZone::system())
}

fn zone_name(zone: &TimeZone) -> String {
    let name = zone.iana_name().filter(|name| *name != "Etc/Unknown");
    name.unwrap_or("UTC").to_owned()
}

fn zone_label(time: &Zoned) -> String {
    let offset = time.offset().seconds();
    let sign = if offset < 0 { '-' } else { '+' };
    let minutes = offset.abs() / 60;
    format!(
        "{} (UTC{sign}{:02}:{:02})",
        zone_name(time.time_zone()),
        minutes / 60,
        minutes % 60
    )
}

fn local(at: i64) -> Zoned {
    zoned(at, TimeZone::system())
}

fn zoned(at: i64, zone: TimeZone) -> Zoned {
    let limit = if at < 0 {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    };
    Timestamp::from_millisecond(at)
        .unwrap_or(limit)
        .to_zoned(zone)
}

/// The two largest units, for example `3 days 4 hours`.
pub fn duration_text(ms: i64) -> String {
    const UNITS: [(&str, i64); 4] = [
        ("day", 86_400_000),
        ("hour", 3_600_000),
        ("minute", 60_000),
        ("second", 1000),
    ];
    let mut words = Vec::new();
    let mut rest = ms.max(0);
    for (name, size) in UNITS {
        let count = rest / size;
        rest %= size;
        if count > 0 {
            words.push(format!(
                "{count} {name}{}",
                if count == 1 { "" } else { "s" }
            ));
        }
        // A gap between units reads as precision that is not there: "3 days 5 seconds".
        if words.len() == 2 || (words.len() == 1 && count == 0) {
            break;
        }
    }
    if words.is_empty() {
        "0 seconds".to_owned()
    } else {
        words.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_have_the_offset_of_their_season() {
        let label = |zone: &str, at: &str| {
            let zone = TimeZone::get(zone).expect("a known zone");
            zone_label(&zoned(parse_iso(at).expect("a time"), zone))
        };
        assert_eq!(
            label("Europe/Helsinki", "2026-12-18T23:04:28Z"),
            "Europe/Helsinki (UTC+02:00)"
        );
        assert_eq!(
            label("Europe/Helsinki", "2026-07-01T12:00:00Z"),
            "Europe/Helsinki (UTC+03:00)"
        );
        assert_eq!(
            label("America/St_Johns", "2026-12-18T12:00:00Z"),
            "America/St_Johns (UTC-03:30)"
        );
        assert_eq!(label("UTC", "2026-12-18T12:00:00Z"), "UTC (UTC+00:00)");
        let night = zoned(
            1_797_635_068_000,
            TimeZone::get("Europe/Helsinki").expect("a known zone"),
        );
        assert_eq!(
            (day(&night), minute(&night)),
            ("2026-12-19".to_owned(), "01:04".to_owned())
        );
    }
}
