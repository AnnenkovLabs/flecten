//! The rows a line stores, with the fields the window never sees.

use std::ops::{Deref, DerefMut};

use fl_base::{Error, Result};
use fl_proto::Validate;
use fl_proto_services::lines::{
    LinesContext, LinesDecision, LinesDigestItem, LinesFeedback, LinesJournalEntry,
    LinesJournalKind, LinesMessageOrigin, LinesProposal, LinesSayArgs, LinesSayResult, LinesWatch,
};
use indexmap::IndexMap;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) fn typed<T: DeserializeOwned>(value: Value) -> Result<T> {
    Ok(fl_base::json::read(value)?)
}

pub(crate) fn value<T: Serialize>(record: &T) -> Result<Value> {
    serde_json::to_value(record).map_err(|error| Error::internal(error.to_string()))
}

pub(crate) fn check<T: Validate>(mut record: T) -> Result<T> {
    record
        .validate("")
        .map_err(|issue| Error::invalid(issue.to_string()))?;
    Ok(record)
}

/// One `say` call of a turn and what became of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Say {
    pub id: String,
    pub args: LinesSayArgs,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    pub result: LinesSayResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<LinesFeedback>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback_line: Option<String>,
}

fn yes() -> bool {
    true
}

/// A row of `journal.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    #[serde(flatten)]
    pub entry: LinesJournalEntry,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dedupe_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watch_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<Vec<LinesContext>>,
    /// Paths of the images and files sent with this message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<LinesMessageOrigin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// What the person did in Flecten just before this message, as the model reads it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<String>,
    /// The line's emoji on this message of the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reaction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<i64>,
    #[serde(default)]
    pub says: Vec<Say>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<LinesFeedback>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback_reason: Option<String>,
    #[serde(default = "yes")]
    pub background: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_at: Option<String>,
    /// Kept until the turn for this event has ended, so that a restart does not lose it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owed: Option<Owed>,
}

/// A turn that has not ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Owed {
    pub prompt: String,
    #[serde(default)]
    pub tries: u32,
    /// When it is tried again after an error; absent while it waits for its turn or runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

impl Journal {
    /// A row to add; `Ledger::entry` gives it its id and time.
    pub fn new(
        kind: LinesJournalKind,
        source: impl Into<String>,
        reason: impl Into<String>,
        decision: LinesDecision,
    ) -> Self {
        Self {
            entry: LinesJournalEntry {
                id: String::new(),
                at: String::new(),
                kind,
                source: source.into(),
                decision,
                reason: reason.into(),
                act: None,
                title: None,
                note: None,
                project: None,
                cost_usd: None,
                tool_call_id: None,
                gate_reason: None,
                excerpt: None,
                undo: None,
                undone: None,
            },
            dedupe_key: None,
            thread_id: None,
            watch_id: None,
            text: None,
            context: None,
            attachments: None,
            notice: None,
            origin: None,
            channel: None,
            actions: None,
            reaction: None,
            sent_at: None,
            says: Vec::new(),
            feedback: None,
            feedback_reason: None,
            background: true,
            due: None,
            cost_at: None,
            owed: None,
        }
    }

    pub(crate) fn parse(value: Value) -> Result<Self> {
        let mut row: Self = typed(value)?;
        row.entry = check(row.entry)?;
        Ok(row)
    }
}

impl Deref for Journal {
    type Target = LinesJournalEntry;

    fn deref(&self) -> &LinesJournalEntry {
        &self.entry
    }
}

impl DerefMut for Journal {
    fn deref_mut(&mut self) -> &mut LinesJournalEntry {
        &mut self.entry
    }
}

/// `channels.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Channels {
    pub paused: bool,
    pub paused_watches: Vec<String>,
    pub requested: Vec<String>,
    pub unread: u64,
    pub away_messages: u64,
    pub proposals: Vec<LinesProposal>,
    pub schedule: IndexMap<String, String>,
}

/// A message held for the digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestRecord {
    #[serde(flatten)]
    pub item: LinesDigestItem,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
}

/// A row of `watches.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchRecord {
    #[serde(flatten)]
    pub watch: LinesWatch,
    #[serde(default)]
    pub failures: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_report_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_body: Option<String>,
}

impl Deref for WatchRecord {
    type Target = LinesWatch;

    fn deref(&self) -> &LinesWatch {
        &self.watch
    }
}

impl DerefMut for WatchRecord {
    fn deref_mut(&mut self) -> &mut LinesWatch {
        &mut self.watch
    }
}
