//! The time and the remarks that travel with a message.

use fl_base::prompt;
use fl_base::strings::fill;
use fl_base::time::{duration_text, local_date, local_date_time, local_day, time_zone_label};
use fl_proto::Issue;
use fl_proto::check::ensure;
use serde::{Deserialize, Serialize};

use crate::message::Message;
use crate::number::whole;

const MINUTE: i64 = 60_000;
/// Below this share of dictated text the remark would only confuse the model.
pub const VOICE_SHARE_MIN: u8 = 7;

/// When a message reached the model, and how the model was told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageTime {
    /// Epoch milliseconds.
    #[serde(deserialize_with = "whole")]
    pub sent_at: i64,
    /// Text for the model. The user's own words are stored and shown without it.
    pub note: String,
}

/// Where the person was when they wrote a message; absent for the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Surface {
    #[serde(rename = "vr")]
    Vr,
}

/// What else the note may say.
#[derive(Debug, Clone, Default)]
pub struct TimeOptions {
    /// When the user wrote it, for a message that waited in the queue.
    pub written_at: Option<i64>,
    /// Text about the time limit of the run, placed first.
    pub limit: Option<String>,
    /// Share of dictated text, 0 to 100.
    pub voice_share: Option<u8>,
    pub surface: Option<Surface>,
}

pub(crate) fn check_voice_share(share: Option<u8>, path: &str) -> Result<(), Issue> {
    ensure(
        share.is_none_or(|share| share <= 100),
        path,
        "voiceShare",
        "Too big: expected at most 100",
    )
}

pub(crate) fn check_time(time: Option<&MessageTime>, path: &str) -> Result<(), Issue> {
    ensure(
        time.is_none_or(|time| time.sent_at >= 0),
        path,
        "time.sentAt",
        "Expected a time",
    )
}

/// When the latest timed message reached the model. The history itself remembers it.
pub fn last_sent_at(history: &[Message]) -> Option<i64> {
    history
        .iter()
        .rev()
        .find_map(|message| message.as_user()?.sent_at)
}

/// Time of a message that reaches the model at `now`. It travels with the message because the system
/// prompt stays frozen for the prompt cache, so its date can be days old.
pub fn message_time(history: &[Message], now: i64, options: &TimeOptions) -> MessageTime {
    let before = last_sent_at(history);
    let gap = before.map_or(0, |before| now - before);
    let waited = options.written_at.map_or(0, |written| now - written);
    let mut sentences = vec![
        fill(
            &prompt!("time/message.md", trim),
            &[
                ("time", &local_date_time(now)),
                ("zone", &time_zone_label(now)),
            ],
        )
        .into_owned(),
    ];
    if gap >= MINUTE {
        let duration = duration_text(gap);
        sentences.push(
            fill(
                &prompt!("time/previous.md", trim),
                &[("duration", &duration)],
            )
            .into_owned(),
        );
    }
    if waited >= MINUTE {
        let duration = duration_text(waited);
        sentences
            .push(fill(&prompt!("time/queued.md", trim), &[("duration", &duration)]).into_owned());
    }
    if before.is_some_and(|before| local_date(before) != local_date(now)) {
        let date = local_day(now);
        sentences
            .push(fill(&prompt!("time/date-changed.md", trim), &[("date", &date)]).into_owned());
    }
    let mut parts = Vec::new();
    parts.extend(options.limit.clone().filter(|limit| !limit.is_empty()));
    parts.push(sentences.join(" "));
    if let Some(share) = options
        .voice_share
        .filter(|share| *share >= VOICE_SHARE_MIN)
    {
        let share = share.to_string();
        parts.push(fill(&prompt!("voice-note.md", trim), &[("share", &share)]).into_owned());
    }
    if options.surface == Some(Surface::Vr) {
        parts.push(prompt!("vr-note.md", trim).to_string());
    }
    MessageTime {
        sent_at: now,
        note: parts.join("\n\n"),
    }
}

/// The text with its note. The note is added after translation, which it must not trigger.
pub fn with_time(text: &str, note: Option<&str>) -> String {
    match note {
        Some(note) => format!("{text}\n\n{note}"),
        None => text.to_owned(),
    }
}
