//! The person's daily rhythm: when they usually rest, per weekday.

use fl_base::time;
use fl_proto_services::lines::{LinesRhythm, LinesRhythmDay};

use super::presence::Activity;
use super::time::{add_days, clock_minutes, local, millis, noon};

struct Rest {
    day: u8,
    /// Minutes after noon.
    start: i64,
    end: i64,
    recent: bool,
}

fn median(mut numbers: Vec<i64>) -> i64 {
    numbers.sort_unstable();
    let count = numbers.len();
    if count == 0 {
        return 0;
    }
    (numbers[count / 2] + numbers[(count - 1) / 2] + 1) / 2
}

fn wall(offset: i64) -> String {
    let minutes = (offset + 720) % 1440;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The longest quiet stretch of each of the last 28 days, from noon to noon.
fn rests(rows: &[Activity], now: i64) -> Vec<Rest> {
    let moments: Vec<_> = rows
        .iter()
        .filter_map(|row| time::parse_iso(&row.at))
        .collect();
    let mut edge = noon(&local(now));
    if millis(&edge) > now {
        edge = add_days(&edge, -1);
    }
    let mut rests = Vec::new();
    for index in 0..28 {
        let end = millis(&edge);
        let day = edge.weekday().to_sunday_zero_offset().unsigned_abs();
        edge = add_days(&edge, -1);
        let first = millis(&edge);
        let inside: Vec<_> = moments
            .iter()
            .copied()
            .filter(|&at| at >= first && at < end)
            .collect();
        if inside.is_empty() {
            continue;
        }
        let (mut start, mut from, mut to) = (first, first, first);
        for next in inside.into_iter().chain([end]) {
            if next - start > to - from {
                (from, to) = (start, next);
            }
            start = next;
        }
        let offset = |at| match at == end {
            true => 1440,
            false => (clock_minutes(at) + 720) % 1440,
        };
        rests.push(Rest {
            day,
            start: offset(from),
            end: offset(to),
            recent: index < 14,
        });
    }
    rests
}

/// What the activity of the last four weeks says about when the person rests.
pub fn rhythm_of(rows: &[Activity], now: i64) -> LinesRhythm {
    let rests = rests(rows, now);
    let days: Vec<_> = (0..7u8)
        .map(|day| {
            let samples: Vec<_> = rests.iter().filter(|rest| rest.day == day).collect();
            // The last two weeks count twice.
            let weighted = || {
                samples
                    .iter()
                    .flat_map(|rest| std::iter::repeat_n(*rest, if rest.recent { 2 } else { 1 }))
            };
            let from = median(weighted().map(|rest| rest.start).collect());
            let to = median(weighted().map(|rest| rest.end).collect());
            let known = rests.len() >= 7 && !samples.is_empty();
            let spread = samples
                .iter()
                .flat_map(|rest| [(rest.start - from).abs(), (rest.end - to).abs()])
                .collect();
            LinesRhythmDay {
                day,
                active_days: samples.len() as u8,
                rest_from: known.then(|| wall(from)),
                rest_to: known.then(|| wall(to)),
                spread_minutes: if known {
                    median(spread).unsigned_abs()
                } else {
                    0
                },
            }
        })
        .collect();
    let spreads = days
        .iter()
        .filter(|day| day.active_days > 0)
        .map(|day| day.spread_minutes as i64)
        .collect();
    LinesRhythm {
        updated_at: Some(time::iso(now)),
        days_observed: rests.len() as u64,
        regular: median(spreads) <= 90,
        days,
    }
}
