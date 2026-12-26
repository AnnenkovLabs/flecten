//! Scheduled prompts.

use fl_proto::check::{datetime, ensure, join, len, opt_len, opt_trimmed};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

str_enum!(ScheduleOutcome {
    Running = "running", Done = "done", Failed = "failed", Stopped = "stopped",
    Interrupted = "interrupted",
});
str_enum!(SchedulePauseReason { Failures = "failures", Missed = "missed" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchedulePause {
    pub reason: SchedulePauseReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleLastRun {
    pub at: String,
    pub chat: String,
    pub outcome: ScheduleOutcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleEntry {
    pub id: String,
    pub title: String,
    pub prompt: String,
    /// Five fields in local time. An entry has this or `at`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    pub new_chat: bool,
    /// The one waiting wake-up of a chat.
    pub wake: bool,
    /// The chat that created it, and the target unless `newChat`.
    pub chat: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub enabled: bool,
    pub failures: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<SchedulePause>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_run: Option<ScheduleLastRun>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_run: Option<String>,
}

/// When an entry runs, ready to be put into words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ScheduleWhen {
    Once {
        at: String,
    },
    /// `days` are 0 (Sunday) to 6.
    Days {
        time: String,
        days: Vec<i64>,
    },
    Monthly {
        time: String,
        day: i64,
    },
    Minutes {
        every: i64,
    },
    Hours {
        every: i64,
        minute: i64,
    },
    Cron {
        expression: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleView {
    #[serde(flatten)]
    pub entry: ScheduleEntry,
    pub when: ScheduleWhen,
}

/// `schedules.changed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SchedulesEvent {
    #[serde(rename = "schedules.changed")]
    Changed { schedules: Vec<ScheduleView> },
}

/// `schedules.save`: without `id` it creates, with `id` it changes the named fields.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSave {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_chat: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wake: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// An ISO time with `Z` or a numeric offset.
fn offset_datetime(text: &str) -> Result<(), Issue> {
    let split = text
        .len()
        .checked_sub(6)
        .and_then(|at| Some((text.get(..at)?, text.get(at..)?)));
    let utc = match split {
        Some((main, offset)) if offset.starts_with(['+', '-']) && !main.ends_with('Z') => {
            // The offset has the shape of a time of day.
            datetime(&format!("2000-01-01T{}Z", &offset[1..]), "", "")?;
            format!("{main}Z")
        }
        _ => text.to_owned(),
    };
    datetime(&utc, "", "")
}

impl Validate for ScheduleEntry {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        len(&self.chat, 1, usize::MAX, path, "chat")
    }
}

impl Validate for ScheduleView {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.entry.validate(path)
    }
}

impl Validate for SchedulesEvent {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let SchedulesEvent::Changed { schedules } = self;
        schedules.validate(&join(path, "schedules"))
    }
}

impl Validate for ScheduleSave {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.id, 1, usize::MAX, path, "id")?;
        opt_len(&self.session_id, 1, usize::MAX, path, "sessionId")?;
        opt_trimmed(&mut self.title, 1, 120, path, "title")?;
        opt_trimmed(&mut self.prompt, 1, 8000, path, "prompt")?;
        opt_trimmed(&mut self.cron, 1, 120, path, "cron")?;
        let at = self
            .at
            .as_deref()
            .is_none_or(|at| offset_datetime(at).is_ok());
        ensure(at, path, "at", "needs an ISO time with an offset")?;
        opt_len(&self.model, 1, usize::MAX, path, "model")
    }
}

parsed!(ScheduleEntry, ScheduleView, SchedulesEvent, ScheduleSave);
