//! What the window sees of Lines.

use fl_proto::check::{count, ensure, join, len, opt_len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::{
    LinesDevice, LinesJournalEntry, LinesLine, LinesSettings, LinesShape, LinesTask, LinesThread,
    LinesWatch,
};
use crate::lines_acts::LinesAct;

str_enum!(LinesInboxKind { Approval = "approval", Question = "question", Ask = "ask", Thread = "thread" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesRisk {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Something any line waits on the person for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesInboxItem {
    pub id: String,
    pub line_id: String,
    pub kind: LinesInboxKind,
    pub title: String,
    pub detail: String,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    /// The title of the task that asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// For an approval: the kind of permission.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risks: Option<Vec<LinesRisk>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

str_enum!(LinesNeedStep { App = "app", Accept = "accept" });
str_enum!(LinesPermissionLevel { Read = "read", Write = "write" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesPermission {
    pub name: String,
    pub level: LinesPermissionLevel,
}

/// Permissions the App still lacks, with the page on GitHub that grants them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesGitHubNeed {
    pub step: LinesNeedStep,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub permissions: Vec<LinesPermission>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesGitHubRepository {
    pub full_name: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub line_id: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub project: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesInstallation {
    pub id: i64,
    pub account: String,
    pub repositories: Vec<LinesGitHubRepository>,
}

/// The person's GitHub App and the repositories it can see.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesGitHubState {
    pub connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_slug: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_login: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person_login: Option<String>,
    /// Why the last look at GitHub failed; absent while it works.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub needs: Vec<LinesGitHubNeed>,
    pub installations: Vec<LinesInstallation>,
}

/// One weekday of the person's rhythm; times are local `HH:MM`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesRhythmDay {
    /// 0 is Sunday.
    pub day: u8,
    #[serde(deserialize_with = "Option::deserialize")]
    pub rest_from: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub rest_to: Option<String>,
    pub spread_minutes: u64,
    /// How many of the last four such weekdays had any activity.
    pub active_days: u8,
}

/// The person's daily rhythm, learned over the last 28 days.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesRhythm {
    #[serde(deserialize_with = "Option::deserialize")]
    pub updated_at: Option<String>,
    /// The rhythm counts as learned from 7.
    pub days_observed: u64,
    pub days: Vec<LinesRhythmDay>,
    /// False when rest times vary by more than 90 minutes.
    pub regular: bool,
}

str_enum!(LinesPresenceState { Active = "active", Around = "around", Away = "away" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesPresence {
    pub state: LinesPresenceState,
    #[serde(deserialize_with = "Option::deserialize")]
    pub device: Option<LinesDevice>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub last_active_at: Option<String>,
    /// When they usually come back, when away and the rhythm is learned.
    #[serde(deserialize_with = "Option::deserialize")]
    pub expected_back_at: Option<String>,
}

str_enum!(LinesActivity {
    Idle = "idle", Thinking = "thinking", Working = "working", Waiting = "waiting",
    Blocked = "blocked",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesDigestItem {
    pub at: String,
    pub source: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub act: Option<LinesAct>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesProposal {
    pub name: String,
    pub description: String,
}

/// What the window sees of one line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesLineState {
    pub line: LinesLine,
    pub session_id: String,
    /// Stopped by its own pause or by pause all.
    pub paused: bool,
    /// Delivered messages the person has not seen.
    pub unread: u64,
    pub activity: LinesActivity,
    /// One short line on what it is doing now.
    #[serde(deserialize_with = "Option::deserialize")]
    pub doing: Option<String>,
    pub tasks: Vec<LinesTask>,
    pub threads: Vec<LinesThread>,
    pub watches: Vec<LinesWatch>,
    /// Newest first, at most 200.
    pub journal: Vec<LinesJournalEntry>,
    /// The line's emoji on messages of the person, by message id.
    #[serde(default)]
    pub reactions: IndexMap<String, String>,
    pub digest: Vec<LinesDigestItem>,
    pub proposals: Vec<LinesProposal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesLineTemplate {
    pub id: String,
    pub name: String,
    pub shape: LinesShape,
    pub role: String,
}

str_enum!(LinesPluginStatus { Running = "running", Stopped = "stopped", Failed = "failed" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesPlugin {
    pub module: String,
    pub channels: Vec<String>,
    pub events: Vec<String>,
    pub status: LinesPluginStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesState {
    pub settings: LinesSettings,
    /// Pause all: every line stopped.
    pub paused: bool,
    /// In the order the person arranged them.
    pub lines: Vec<LinesLineState>,
    pub rhythm: LinesRhythm,
    pub presence: LinesPresence,
    /// Newest first.
    pub inbox: Vec<LinesInboxItem>,
    /// Line templates from `prompts/lines/templates/`.
    pub templates: Vec<LinesLineTemplate>,
    pub plugins: Vec<LinesPlugin>,
}

impl Validate for LinesInboxItem {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.title, 0, 200, path, "title")?;
        len(&self.detail, 0, 2000, path, "detail")?;
        opt_len(&self.explanation, 0, 200, path, "explanation")
    }
}

impl Validate for LinesGitHubState {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for LinesRhythm {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.days.len(), 7, 7, path, "days")?;
        let ok = self
            .days
            .iter()
            .all(|day| day.day <= 6 && day.active_days <= 4);
        ensure(ok, path, "days", "Day out of range")
    }
}

impl Validate for LinesLineState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.line.validate(&join(path, "line"))?;
        opt_len(&self.doing, 0, 120, path, "doing")?;
        self.threads.validate(&join(path, "threads"))?;
        self.watches.validate(&join(path, "watches"))?;
        self.journal.validate(&join(path, "journal"))
    }
}

impl Validate for LinesState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.lines.validate(&join(path, "lines"))?;
        self.rhythm.validate(&join(path, "rhythm"))?;
        self.inbox.validate(&join(path, "inbox"))
    }
}

parsed!(
    LinesInboxItem,
    LinesGitHubState,
    LinesRhythm,
    LinesLineState,
    LinesState
);
