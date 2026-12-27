//! What the model sends to the `memory` tool, and which records a message showed it.

use fl_proto::check::{count, datetime, ensure, join, len, opt_len, opt_trimmed, read, trimmed};
use fl_proto::dictionary::DictionaryEntry;
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::memory::{MemoryForget, MemoryPriority};
use crate::page_command::trimmed_list;

const MAX_REFERENCES: usize = 5024;

str_enum!(
    /// How much of a record the model saw. A summarized one is gone but may be retold in a summary.
    MemoryLevel { Index = "index", Full = "full", Invalidated = "invalidated", Summarized = "summarized" }
);

/// A record inside a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryReference {
    pub id: String,
    pub revision: u64,
    pub level: MemoryLevel,
}

/// Memory text for the model with the records in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryDelivery {
    pub text: String,
    pub references: Vec<MemoryReference>,
}

/// Checks the references of one message at `path`.
pub fn check_memory_references(references: &[MemoryReference], path: &str) -> Result<(), Issue> {
    count(references.len(), 0, MAX_REFERENCES, path, "")?;
    references
        .iter()
        .enumerate()
        .try_for_each(|(index, reference)| {
            let path = join(path, &index.to_string());
            len(&reference.id, 1, usize::MAX, &path, "id")?;
            ensure(
                reference.revision > 0,
                &path,
                "revision",
                "Expected a positive number",
            )
        })
}

str_enum!(EvidenceRole { User = "user", Tool = "tool" });

/// Words of the chat that support a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateEvidence {
    pub role: EvidenceRole,
    pub quote: String,
}

/// A record the model wants to save, before its evidence is found in the chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MemoryCandidate {
    pub key: String,
    pub kind: String,
    pub summary: String,
    pub content: String,
    pub reason: String,
    #[serde(default)]
    pub cues: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topics: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applies_when: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<DictionaryEntry>,
    pub priority: MemoryPriority,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    pub expected_revision: u64,
    pub evidence: Vec<CandidateEvidence>,
}

/// A validated command.
#[derive(Debug, Clone, PartialEq)]
pub enum MemoryCommand {
    Topics {
        cursor: Option<u64>,
    },
    List {
        kind: Option<String>,
        topic: Option<String>,
        query: Option<String>,
        cursor: Option<u64>,
    },
    /// One to six ids.
    Read {
        ids: Vec<String>,
    },
    Sources,
    Save(Box<MemoryCandidate>),
    /// Up to eight saves and eight removals together.
    Reconcile {
        save: Vec<MemoryCandidate>,
        forget: Vec<MemoryForget>,
    },
    Forget(MemoryForget),
}

impl MemoryCommand {
    /// Reads the arguments of a call.
    pub fn parse(value: Value) -> Result<Self, Issue> {
        read::<RawCommand>(value)?.checked()
    }

    /// `parse` for callers that may only read.
    pub fn parse_read(value: Value) -> Result<Self, Issue> {
        let command = Self::parse(value)?;
        ensure(
            command.is_read(),
            "",
            "operation",
            "Expected topics, list, read or sources",
        )?;
        Ok(command)
    }

    /// Whether the command leaves the memory as it is.
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            Self::Topics { .. } | Self::List { .. } | Self::Read { .. } | Self::Sources
        )
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum RawCommand {
    Topics {
        cursor: Option<u64>,
    },
    List {
        kind: Option<String>,
        topic: Option<String>,
        query: Option<String>,
        cursor: Option<u64>,
    },
    Read {
        id: Option<String>,
        ids: Option<Vec<String>>,
    },
    Sources {},
    Save(Box<RawSave>),
    Reconcile {
        #[serde(default)]
        save: Vec<RawSave>,
        #[serde(default)]
        forget: Vec<MemoryForget>,
    },
    Forget(MemoryForget),
}

/// Only a new record gets the defaults. A partial update must never silently reclassify a lesson
/// or demote a critical record, even when the revision matches.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawSave {
    key: String,
    kind: Option<String>,
    summary: String,
    content: String,
    reason: String,
    #[serde(default)]
    cues: Vec<String>,
    topics: Option<Vec<String>>,
    applies_when: Option<String>,
    dictionary: Option<DictionaryEntry>,
    priority: Option<MemoryPriority>,
    expires_at: Option<String>,
    #[serde(default)]
    expected_revision: u64,
    evidence: Vec<CandidateEvidence>,
}

impl RawSave {
    fn checked(self, path: &str) -> Result<MemoryCandidate, Issue> {
        let complete =
            self.expected_revision == 0 || (self.kind.is_some() && self.priority.is_some());
        let message = "For an update, read the current record and include both kind and priority.";
        ensure(complete, path, "", message)?;
        let mut candidate = MemoryCandidate {
            key: self.key,
            kind: self.kind.unwrap_or_else(|| "context".to_owned()),
            summary: self.summary,
            content: self.content,
            reason: self.reason,
            cues: self.cues,
            topics: self.topics,
            applies_when: self.applies_when,
            dictionary: self.dictionary,
            priority: self.priority.unwrap_or_default(),
            expires_at: self.expires_at,
            expected_revision: self.expected_revision,
            evidence: self.evidence,
        };
        candidate.validate(path)?;
        Ok(candidate)
    }
}

impl RawCommand {
    fn checked(self) -> Result<MemoryCommand, Issue> {
        match self {
            RawCommand::Topics { cursor } => Ok(MemoryCommand::Topics { cursor }),
            RawCommand::List {
                kind,
                topic,
                query,
                cursor,
            } => {
                kind.as_deref()
                    .map_or(Ok(()), |kind| check_memory_kind(kind, "", "kind"))?;
                opt_len(&topic, 1, 64, "", "topic")?;
                opt_len(&query, 0, 160, "", "query")?;
                Ok(MemoryCommand::List {
                    kind,
                    topic,
                    query,
                    cursor,
                })
            }
            RawCommand::Read { id, ids } => {
                ensure(id.is_some() != ids.is_some(), "", "", "Choose id or ids")?;
                let ids = ids.unwrap_or_else(|| Vec::from_iter(id));
                count(ids.len(), 1, 6, "", "ids")?;
                ids.iter().try_for_each(|id| len(id, 1, 160, "", "ids"))?;
                Ok(MemoryCommand::Read { ids })
            }
            RawCommand::Sources {} => Ok(MemoryCommand::Sources),
            RawCommand::Save(save) => Ok(MemoryCommand::Save(Box::new(save.checked("")?))),
            RawCommand::Reconcile { save, forget } => {
                count(save.len(), 0, 8, "", "save")?;
                count(forget.len(), 0, 8, "", "forget")?;
                ensure(
                    save.len() + forget.len() > 0,
                    "",
                    "",
                    "Provide save or forget operations",
                )?;
                forget.iter().try_for_each(check_forget)?;
                let checked =
                    |(index, save): (usize, RawSave)| save.checked(&format!("save.{index}"));
                let save = save
                    .into_iter()
                    .enumerate()
                    .map(checked)
                    .collect::<Result<_, _>>()?;
                Ok(MemoryCommand::Reconcile { save, forget })
            }
            RawCommand::Forget(forget) => {
                check_forget(&forget)?;
                Ok(MemoryCommand::Forget(forget))
            }
        }
    }
}

fn check_forget(forget: &MemoryForget) -> Result<(), Issue> {
    len(&forget.id, 1, 160, "", "id")?;
    ensure(
        forget.expected_revision > 0,
        "",
        "expectedRevision",
        "Expected a positive number",
    )
}

/// Text that starts with `first` and goes on with letters, digits or `rest`.
fn check_name(
    text: &str,
    max: usize,
    first: fn(u8) -> bool,
    rest: &[u8],
    path: &str,
    key: &str,
) -> Result<(), Issue> {
    len(text, 1, max, path, key)?;
    let fits = text.bytes().enumerate().all(|(index, byte)| match index {
        0 => first(byte),
        _ => byte.is_ascii_lowercase() || byte.is_ascii_digit() || rest.contains(&byte),
    });
    ensure(fits, path, key, "Invalid string")
}

/// Requires a record key such as `project/build`.
pub fn check_memory_key(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    check_name(
        text,
        160,
        |byte| byte.is_ascii_lowercase() || byte.is_ascii_digit(),
        b"._/-",
        path,
        key,
    )
}

/// Requires a kind such as `lesson`.
pub fn check_memory_kind(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    check_name(text, 64, |byte| byte.is_ascii_lowercase(), b"_-", path, key)
}

/// Requires an ISO-8601 time in UTC or with an offset such as `+02:00`.
pub fn check_offset_datetime(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    let offset = text
        .len()
        .checked_sub(6)
        .and_then(|at| text.split_at_checked(at));
    let utc = match offset {
        Some((time, offset)) if is_offset(offset.as_bytes()) => format!("{time}Z"),
        _ => text.to_owned(),
    };
    datetime(&utc, path, key).map_err(|_| Issue::at(path, key, "Invalid ISO-8601 timestamp"))
}

fn is_offset(text: &[u8]) -> bool {
    let [b'+' | b'-', h1, h2, b':', m1, m2] = text else {
        return false;
    };
    let digits = [h1, h2, m1, m2].iter().all(|digit| digit.is_ascii_digit());
    digits && [*h1, *h2] < *b"24" && *m1 < b'6'
}

impl Validate for MemoryCandidate {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        check_memory_key(&self.key, path, "key")?;
        check_memory_kind(&self.kind, path, "kind")?;
        trimmed(&mut self.summary, 1, 160, path, "summary")?;
        trimmed(&mut self.content, 1, 1600, path, "content")?;
        trimmed(&mut self.reason, 1, 500, path, "reason")?;
        trimmed_list(&mut self.cues, (0, 8), 80, path, "cues")?;
        trimmed_list(
            self.topics.as_deref_mut().unwrap_or_default(),
            (0, 3),
            64,
            path,
            "topics",
        )?;
        opt_trimmed(&mut self.applies_when, 1, 300, path, "appliesWhen")?;
        if let Some(entry) = &mut self.dictionary {
            let path = join(path, "dictionary");
            ensure(
                entry.source.is_none() && entry.revision.is_none(),
                &path,
                "",
                "Unrecognized key",
            )?;
            entry.validate(&path)?;
        }
        if let Some(time) = &self.expires_at {
            check_offset_datetime(time, path, "expiresAt")?;
        }
        count(self.evidence.len(), 1, 4, path, "evidence")?;
        let mut quotes = self.evidence.iter().enumerate();
        quotes.try_for_each(|(at, item)| {
            len(&item.quote, 8, 1200, path, &format!("evidence.{at}.quote"))
        })
    }
}

parsed!(MemoryCandidate);
