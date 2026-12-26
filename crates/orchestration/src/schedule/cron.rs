//! Cron expressions in the local time of the user.

use fl_base::{Error, Result};
use fl_proto_services::schedule::ScheduleWhen;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

/// A parsed expression. The lists are sorted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cron {
    minutes: Vec<i64>,
    hours: Vec<i64>,
    days: Vec<i64>,
    months: Vec<i64>,
    /// 0 is Sunday.
    weekdays: Vec<i64>,
    any_day: bool,
    any_weekday: bool,
}

type Field = (&'static str, i64, i64);

const FIELDS: [Field; 5] = [
    ("minute", 0, 59),
    ("hour", 0, 23),
    ("day of month", 1, 31),
    ("month", 1, 12),
    ("day of week", 0, 7),
];
/// Far enough to reach the next 29 February across a skipped leap year.
const SEARCH_DAYS: i64 = 366 * 9;

fn number(text: &str) -> Option<i64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| text.parse().unwrap_or(i64::MAX))
}

/// The values of one item of a list: `*`, `5`, `1-5`, each with an optional `/step`.
fn values(part: &str, low: i64, high: i64) -> Option<Vec<i64>> {
    let (range, step) = match part.split_once('/') {
        Some((range, step)) => (range, Some(number(step)?)),
        None => (part, None),
    };
    let (from, to) = match range.split_once('-') {
        _ if range == "*" => (low, high),
        Some((first, last)) => (number(first)?, number(last)?),
        // "5/10" runs from 5 to the end of the field.
        None => number(range).map(|from| (from, if step.is_some() { high } else { from }))?,
    };
    let every = step.unwrap_or(1);
    let valid = every >= 1 && from >= low && to <= high && from <= to;
    let every = usize::try_from(every).unwrap_or(usize::MAX);
    valid.then(|| (from..=to).step_by(every).collect())
}

fn numbers(source: &str, (name, low, high): Field) -> Result<Vec<i64>> {
    let mut found = Vec::new();
    for part in source.split(',') {
        found.extend(values(part, low, high).ok_or_else(|| {
            Error::invalid(format!(
                "cron {name} \"{source}\" is not valid. Use {low}-{high}, *, lists, ranges and /steps."
            ))
        })?);
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

impl Cron {
    pub(crate) fn parse(expression: &str) -> Result<Self> {
        let fields: Vec<&str> = expression
            .split(' ')
            .filter(|field| !field.is_empty())
            .collect();
        let [minute, hour, day, month, weekday] = fields[..] else {
            return Err(Error::invalid(
                "cron needs five fields: minute hour day-of-month month day-of-week.",
            ));
        };
        let mut weekdays = numbers(weekday, FIELDS[4])?;
        weekdays.iter_mut().for_each(|day| *day %= 7);
        weekdays.sort_unstable();
        weekdays.dedup();
        Ok(Self {
            minutes: numbers(minute, FIELDS[0])?,
            hours: numbers(hour, FIELDS[1])?,
            days: numbers(day, FIELDS[2])?,
            months: numbers(month, FIELDS[3])?,
            weekdays,
            any_day: day.starts_with('*'),
            any_weekday: weekday.starts_with('*'),
        })
    }

    fn on_day(&self, date: Date) -> bool {
        if !self.months.contains(&date.month().into()) {
            return false;
        }
        let day = self.days.contains(&date.day().into());
        let weekday = self
            .weekdays
            .contains(&date.weekday().to_sunday_zero_offset().into());
        // As in cron: when both are restricted, either one is enough.
        if self.any_day || self.any_weekday {
            day && weekday
        } else {
            day || weekday
        }
    }

    /// The first matching local time after `after`. A time skipped by the spring clock change runs
    /// right after the jump; a time repeated in autumn runs once.
    pub(crate) fn next(&self, after: i64) -> Option<i64> {
        self.next_in(after, &TimeZone::system())
    }

    pub(super) fn next_in(&self, after: i64, zone: &TimeZone) -> Option<i64> {
        let start = Timestamp::from_millisecond(after)
            .ok()?
            .to_zoned(zone.clone())
            .date();
        for offset in 0..=SEARCH_DAYS {
            let day = start.checked_add(Span::new().days(offset)).ok()?;
            if !self.on_day(day) {
                continue;
            }
            for hour in &self.hours {
                for minute in &self.minutes {
                    let time = day.at(*hour as i8, *minute as i8, 0, 0);
                    let at = zone.to_ambiguous_zoned(time).compatible().ok()?;
                    let at = at.timestamp().as_millisecond();
                    if at > after {
                        return Some(at);
                    }
                }
            }
        }
        None
    }
}

/// The step of a list that is every Nth value of a whole cycle, such as 0, 15, 30, 45.
fn step_of(values: &[i64], cycle: i64) -> Option<i64> {
    let every = values.get(1).map_or(cycle, |second| second - values[0]);
    let whole = values.len() as i64 * every == cycle;
    let even = values
        .iter()
        .zip(0..)
        .all(|(value, index)| *value == index * every);
    (whole && even).then_some(every)
}

/// The expression ready to be put into words.
pub(crate) fn describe(expression: &str) -> Result<ScheduleWhen> {
    let cron = Cron::parse(expression)?;
    Ok(cron.when().unwrap_or_else(|| ScheduleWhen::Cron {
        expression: expression.to_owned(),
    }))
}

impl Cron {
    fn when(&self) -> Option<ScheduleWhen> {
        if self.months.len() != 12 {
            return None;
        }
        let all_days = self.any_day && self.days.len() == 31;
        let all_weekdays = self.any_weekday && self.weekdays.len() == 7;
        let one_minute = (self.minutes.len() == 1).then(|| self.minutes[0]);
        if let (Some(minute), [hour]) = (one_minute, &self.hours[..]) {
            let time = format!("{hour:02}:{minute:02}");
            if all_days {
                return Some(ScheduleWhen::Days {
                    time,
                    days: self.weekdays.clone(),
                });
            }
            return match self.days[..] {
                [day] if all_weekdays => Some(ScheduleWhen::Monthly { time, day }),
                _ => None,
            };
        }
        if !all_days || !all_weekdays {
            return None;
        }
        match one_minute {
            Some(minute) if self.hours.len() == 24 => {
                Some(ScheduleWhen::Hours { every: 1, minute })
            }
            Some(minute) => {
                step_of(&self.hours, 24).map(|every| ScheduleWhen::Hours { every, minute })
            }
            None if self.hours.len() == 24 => {
                step_of(&self.minutes, 60).map(|every| ScheduleWhen::Minutes { every })
            }
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kyiv() -> TimeZone {
        TimeZone::get("Europe/Kyiv").unwrap()
    }

    fn at(text: &str) -> i64 {
        let time: jiff::civil::DateTime = text.parse().unwrap();
        kyiv()
            .to_ambiguous_zoned(time)
            .compatible()
            .unwrap()
            .timestamp()
            .as_millisecond()
    }

    fn next(expression: &str, after: i64) -> Option<i64> {
        Cron::parse(expression).unwrap().next_in(after, &kyiv())
    }

    fn after(expression: &str, text: &str) -> Option<i64> {
        next(expression, at(text))
    }

    #[test]
    fn lists_ranges_steps_and_weekdays() {
        let nine = after("0 9 * * 1-5", "2027-01-08T09:00");
        assert_eq!(nine, Some(at("2027-01-11T09:00")));
        let steps = after("*/15 8,20 * * *", "2027-01-08T08:45");
        assert_eq!(steps, Some(at("2027-01-08T20:00")));
        assert_eq!(
            after("0 0 * * 7", "2027-01-08T12:00"),
            Some(at("2027-01-10T00:00"))
        );
        // Both day fields restricted: either one is enough.
        assert_eq!(
            after("0 0 15 * 1", "2027-01-08T00:00"),
            Some(at("2027-01-11T00:00"))
        );
        let refused = [
            ("61 * * * *", "minute"),
            ("* * *", "five fields"),
            ("*/0 * * * *", "minute"),
            ("1-5-7 * * * *", "minute"),
            ("* 9/2/3 * * *", "hour"),
            ("* * 0 * *", "day of month"),
            ("* * * *\t *", "month"),
            ("* * * * 5-1", "day of week"),
        ];
        for (expression, name) in refused {
            let message = Cron::parse(expression).unwrap_err().message;
            assert!(message.contains(name), "{expression}: {message}");
        }
    }

    #[test]
    fn month_ends_and_leap_days() {
        assert_eq!(
            after("0 9 31 * *", "2027-01-31T09:00"),
            Some(at("2027-03-31T09:00"))
        );
        assert_eq!(
            after("0 0 29 2 *", "2027-01-01T00:00"),
            Some(at("2028-02-29T00:00"))
        );
        assert_eq!(after("0 0 31 2 *", "2027-01-01T00:00"), None);
    }

    #[test]
    fn daylight_saving() {
        // 03:00 to 04:00 does not exist in Kyiv on 28 March 2027.
        let skipped = after("30 3 * * *", "2027-03-28T00:00").unwrap();
        assert_eq!(skipped, at("2027-03-28T04:30"));
        assert_eq!(next("30 3 * * *", skipped), Some(at("2027-03-29T03:30")));
        // 03:00 to 04:00 happens twice on 31 October 2027.
        let repeated = after("30 3 * * *", "2027-10-31T00:00").unwrap();
        assert_eq!(next("30 3 * * *", repeated), Some(at("2027-11-01T03:30")));
    }

    #[test]
    fn describes_what_it_can_put_into_words() {
        let days = |time: &str, days| ScheduleWhen::Days {
            time: time.into(),
            days,
        };
        let cases = [
            ("0 9 * * 1-5", days("09:00", vec![1, 2, 3, 4, 5])),
            ("5 18 * * *", days("18:05", (0..7).collect())),
            (
                "0 9 1 * *",
                ScheduleWhen::Monthly {
                    time: "09:00".into(),
                    day: 1,
                },
            ),
            ("*/15 * * * *", ScheduleWhen::Minutes { every: 15 }),
            (
                "20 * * * *",
                ScheduleWhen::Hours {
                    every: 1,
                    minute: 20,
                },
            ),
            (
                "20 */6 * * *",
                ScheduleWhen::Hours {
                    every: 6,
                    minute: 20,
                },
            ),
        ];
        for (expression, when) in cases {
            assert_eq!(describe(expression).unwrap(), when);
        }
        for expression in ["*/7 * * * *", "0 9 * 1 *", "*/15 9 * * *", "0 9 1 * 1"] {
            let raw = ScheduleWhen::Cron {
                expression: expression.into(),
            };
            assert_eq!(describe(expression).unwrap(), raw);
        }
    }
}
