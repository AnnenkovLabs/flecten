//! Where the person is now and on which device, learned from what they do.

use fl_base::{Result, time};
use fl_proto_services::lines::{
    LinesDevice, LinesPresence, LinesPresenceState, LinesRhythm, LinesSettings,
};
use futures_util::future::try_join_all;
use serde::{Deserialize, Serialize};

use super::files::{Files, Saving};
use super::records::{typed, value};
use super::rhythm::rhythm_of;
use super::time::{DAY, MINUTE, add_days, clock, local, local_timestamp};

/// A row of `activity.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub at: String,
    pub device: LinesDevice,
}

/// `checkins.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkins {
    /// Epoch milliseconds.
    #[serde(deserialize_with = "Option::deserialize")]
    pub away_since: Option<i64>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub last_writer: Option<LinesDevice>,
}

/// What one sign of life told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Returned {
    pub returned: bool,
    /// They were away long enough for a digest.
    pub digest: bool,
}

/// How a device is named to the model.
pub fn device_words(device: LinesDevice) -> &'static str {
    match device {
        LinesDevice::Desktop => "the desktop app",
        LinesDevice::Browser => "Flecten in a browser",
        LinesDevice::Phone => "the phone",
        LinesDevice::Plugin => "a plugin",
    }
}

fn rows_of(rows: &[Activity]) -> Result<Vec<serde_json::Value>> {
    rows.iter().map(value).collect()
}

/// The person's presence, kept in the home of Lines.
pub struct Presence {
    files: Files,
    rows: Vec<Activity>,
    last: Option<Activity>,
    pub rhythm: LinesRhythm,
    pub value: LinesPresence,
    pub counts: Checkins,
}

impl Presence {
    /// Reads what is known so far.
    pub fn new(files: Files) -> Result<Self> {
        let rows: Vec<Activity> = files
            .rows("activity.jsonl")?
            .into_iter()
            .map(typed)
            .collect::<Result<_>>()?;
        let counts = match files.read("checkins.json")? {
            Some(value) => typed(value)?,
            None => Checkins::default(),
        };
        let mut presence = Self {
            last: rows.last().cloned(),
            rhythm: rhythm_of(&rows, time::now_ms()),
            value: LinesPresence {
                state: LinesPresenceState::Around,
                device: None,
                last_active_at: None,
                expected_back_at: None,
            },
            counts,
            rows,
            files,
        };
        presence.refresh();
        Ok(presence)
    }

    /// Drops activity older than eight weeks and learns the rhythm again.
    pub fn learn(&mut self) -> Saving {
        let now = time::now_ms();
        self.rows
            .retain(|row| time::parse_iso(&row.at).is_some_and(|at| now - at < 56 * DAY));
        self.rhythm = rhythm_of(&self.rows, now);
        self.refresh();
        let writes = rows_of(&self.rows).and_then(|rows| {
            Ok([
                self.files.log("activity.jsonl", &rows),
                self.files.save("rhythm.json", &value(&self.rhythm)?),
                self.save(),
            ])
        });
        Box::pin(async move {
            try_join_all(writes?).await?;
            Ok(())
        })
    }

    /// Writes the counters.
    pub fn save(&self) -> Saving {
        match value(&self.counts) {
            Ok(counts) => self.files.save("checkins.json", &counts),
            Err(error) => Box::pin(std::future::ready(Err(error))),
        }
    }

    /// Whether the fixed quiet hours are on.
    pub fn quiet(&self, settings: &LinesSettings) -> bool {
        let Some(hours) = &settings.quiet_hours else {
            return false;
        };
        let now = clock(time::now_ms());
        if hours.from <= hours.to {
            now >= hours.from && now < hours.to
        } else {
            now >= hours.from || now < hours.to
        }
    }

    /// Brings `value` up to the present moment.
    pub fn refresh(&mut self) {
        let now = time::now_ms();
        let last = self
            .last
            .as_ref()
            .and_then(|row| time::parse_iso(&row.at))
            .unwrap_or(now - 10 * MINUTE);
        let mut away_since = last + 360 * MINUTE;
        let mut back = None;
        for delta in [0, 1] {
            let mut date = add_days(&local(now), delta);
            let weekday = usize::from(date.weekday().to_sunday_zero_offset().unsigned_abs());
            let Some(rest) = self.rhythm.days.get(weekday) else {
                continue;
            };
            let (Some(from), Some(to)) = (&rest.rest_from, &rest.rest_to) else {
                continue;
            };
            let at = |date: &jiff::Zoned, wall: &str| {
                local_timestamp(&format!("{}T{wall}", date.date()))
            };
            let Some(until) = at(&date, to) else { continue };
            if until > now {
                back = back.or(Some(until));
            }
            if from > to {
                date = add_days(&date, -1);
            }
            let Some(start) = at(&date, from) else {
                continue;
            };
            let spread = rest.spread_minutes as i64 * MINUTE;
            if self.rhythm.regular && now < until + spread {
                away_since = away_since.min((start - spread).max(last + 30 * MINUTE));
            }
        }
        let state = if now - last < 10 * MINUTE {
            LinesPresenceState::Active
        } else if now >= away_since {
            LinesPresenceState::Away
        } else {
            LinesPresenceState::Around
        };
        let away = state == LinesPresenceState::Away;
        self.counts.away_since = away.then(|| self.counts.away_since.unwrap_or(away_since));
        self.value = LinesPresence {
            state,
            last_active_at: self.last.as_ref().map(|row| row.at.clone()),
            device: self.last.as_ref().map(|row| row.device),
            expected_back_at: back.filter(|_| away).map(time::iso),
        };
    }

    /// Takes a sign of life; `written` says that the person wrote something.
    pub fn record(&mut self, device: LinesDevice, written: bool) -> (Returned, Saving) {
        self.refresh();
        let away = self.counts.away_since;
        let now = time::now_ms();
        let previous = self
            .rows
            .iter()
            .rfind(|row| row.device == device)
            .and_then(|row| time::parse_iso(&row.at));
        let row = Activity {
            at: time::iso(now),
            device,
        };
        self.last = Some(row.clone());
        if written {
            self.counts.last_writer = Some(device);
        }
        self.refresh();
        let mut added = None;
        if previous.is_none_or(|at| now - at >= 5 * MINUTE) {
            self.rows.push(row);
            added = Some(rows_of(&self.rows).map(|rows| self.files.add("activity.jsonl", &rows)));
        }
        let saved = self.save();
        let told = Returned {
            returned: away.is_some(),
            digest: away.is_some_and(|away| now - away >= 240 * MINUTE),
        };
        let saving: Saving = Box::pin(async move {
            if let Some(added) = added {
                added?.await?;
            }
            saved.await
        });
        (told, saving)
    }

    /// One sentence for the model.
    pub fn describe(&self) -> String {
        let (Some(device), Some(last)) = (
            self.value.device,
            self.value
                .last_active_at
                .as_deref()
                .and_then(time::parse_iso),
        ) else {
            return "No activity recorded yet.".to_owned();
        };
        let words = device_words(device);
        match self.value.state {
            LinesPresenceState::Active => format!("Active on {words}."),
            LinesPresenceState::Around => {
                let minutes = (time::now_ms() - last).div_euclid(MINUTE);
                format!("Around, last seen {minutes} minutes ago on {words}.")
            }
            LinesPresenceState::Away => {
                let back = self
                    .value
                    .expected_back_at
                    .as_deref()
                    .and_then(time::parse_iso);
                let back = back.map_or_else(String::new, |at| {
                    format!(", usually back around {}", clock(at))
                });
                format!("Away since {}{back}.", clock(last))
            }
        }
    }
}
