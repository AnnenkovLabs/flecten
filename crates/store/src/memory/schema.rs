//! Limits and checks of memory records.

use std::collections::HashSet;

use fl_base::strings::trim;
use fl_base::time::{is_utc_datetime, parse_iso};
use fl_events::memory::{MemoryEvidence, MemoryRecord, MemoryRole, MemoryStatus, MemoryWrite};
use fl_proto::check::{count, ensure, join, len, opt_len};
use fl_proto::dictionary::DictionaryEntry;
use fl_proto::{Issue, Validate};
use serde::{Deserialize, Serialize};

/// The most active records of one project.
pub const MEMORY_ACTIVE_LIMIT: usize = 500;
/// The most records with the forgotten ones.
pub const MEMORY_RECORD_LIMIT: usize = 5_000;
/// The most replaced versions that are kept.
pub const MEMORY_HISTORY_LIMIT: usize = 5_000;
/// The largest memory file.
pub const MEMORY_FILE_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MemoryFile {
    pub version: u32,
    pub records: Vec<MemoryRecord>,
    /// Replaced versions, the oldest first.
    pub history: Vec<MemoryRecord>,
}

impl MemoryFile {
    pub fn empty() -> Self {
        Self {
            version: 2,
            records: Vec::new(),
            history: Vec::new(),
        }
    }

    pub fn check(&mut self) -> Result<(), Issue> {
        ensure(
            self.version == 2,
            "",
            "version",
            "Invalid input: expected 2",
        )?;
        count(self.records.len(), 0, MEMORY_RECORD_LIMIT, "", "records")?;
        count(self.history.len(), 0, MEMORY_HISTORY_LIMIT, "", "history")?;
        for record in self.records.iter_mut().chain(&mut self.history) {
            check_memory_record(record)?;
        }
        let active = active_count(&self.records) <= MEMORY_ACTIVE_LIMIT;
        ensure(active, "", "records", "active memory limit exceeded")?;
        let distinct = |text: fn(&MemoryRecord) -> &str| {
            let seen: HashSet<&str> = self.records.iter().map(text).collect();
            seen.len() == self.records.len()
        };
        ensure(
            distinct(|record| &record.id),
            "",
            "records",
            "duplicate memory ids",
        )?;
        ensure(
            distinct(|record| &record.key),
            "",
            "records",
            "duplicate memory keys",
        )
    }
}

pub(super) fn active_count(records: &[MemoryRecord]) -> usize {
    let active = records
        .iter()
        .filter(|record| record.status == MemoryStatus::Active);
    active.count()
}

/// The moment of a date with time and `Z` or an offset, as the records keep it.
pub(super) fn moment(text: &str) -> Option<i64> {
    let (local, zone) = match text.strip_suffix('Z') {
        Some(local) => (local, "Z"),
        None => text.split_at_checked(text.len().checked_sub(6)?)?,
    };
    if let Some(offset) = zone.strip_prefix(['+', '-'])
        && !is_utc_datetime(&format!("2000-01-01T{offset}:00Z"))
    {
        return None;
    }
    // The seconds can be missing.
    let seconds = if local.len() == 16 { ":00" } else { "" };
    let shaped =
        is_utc_datetime(&format!("{local}{seconds}Z")) && zone.starts_with(['Z', '+', '-']);
    parse_iso(&format!("{local}{seconds}{zone}")).filter(|_| shaped)
}

fn text(value: &str, limit: usize, key: &str) -> Result<(), Issue> {
    len(value, 1, limit, "", key)?;
    ensure(
        !trim(value).is_empty(),
        "",
        key,
        "Invalid input: the text is blank",
    )
}

fn timestamp(value: &str, key: &str) -> Result<(), Issue> {
    ensure(moment(value).is_some(), "", key, "Invalid ISO datetime")
}

/// Checks the name of a record, such as `preference/answers`.
pub fn check_memory_key(key: &str) -> Result<(), Issue> {
    text(key, 160, "key")?;
    let word = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let shaped = key.starts_with(|first: char| first.is_ascii() && word(first as u8))
        && key
            .bytes()
            .all(|byte| word(byte) || b"._/-".contains(&byte));
    ensure(
        shaped,
        "",
        "key",
        "Use lowercase letters, numbers and . _ / -",
    )
}

/// Checks the category of a record, such as `preference`.
pub fn check_memory_kind(kind: &str) -> Result<(), Issue> {
    text(kind, 64, "kind")?;
    let word =
        |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte);
    let shaped =
        kind.starts_with(|first: char| first.is_ascii_lowercase()) && kind.bytes().all(word);
    ensure(shaped, "", "kind", "Use lowercase letters, numbers and _ -")
}

fn check_evidence(evidence: &MemoryEvidence) -> Result<(), Issue> {
    text(&evidence.session_id, 256, "sessionId")?;
    text(&evidence.quote, 4_000, "quote")?;
    text(&evidence.reference, 512, "reference")?;
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    let digest = evidence.digest.len() == 64 && evidence.digest.bytes().all(hex);
    ensure(digest, "", "digest", "Invalid string")
}

/// What a draft and a saved record have in common.
struct Fields<'a> {
    key: &'a str,
    kind: &'a str,
    texts: [(&'a str, usize, &'static str); 3],
    cues: &'a [String],
    topics: Option<&'a [String]>,
    applies_when: &'a Option<String>,
    dictionary: Option<&'a mut DictionaryEntry>,
    sources: &'a [MemoryEvidence],
    expires_at: Option<&'a str>,
}

macro_rules! fields {
    ($record:expr) => {
        Fields {
            key: &$record.key,
            kind: &$record.kind,
            texts: [
                (&$record.summary, 300, "summary"),
                (&$record.content, 8_000, "content"),
                (&$record.reason, 2_000, "reason"),
            ],
            cues: &$record.cues,
            topics: $record.topics.as_deref(),
            applies_when: &$record.applies_when,
            dictionary: $record.dictionary.as_mut(),
            sources: &$record.sources,
            expires_at: $record.expires_at.as_deref(),
        }
    };
}

fn check_fields(fields: Fields<'_>) -> Result<(), Issue> {
    check_memory_key(fields.key)?;
    check_memory_kind(fields.kind)?;
    for (value, limit, key) in fields.texts {
        text(value, limit, key)?;
    }
    count(fields.cues.len(), 0, 16, "", "cues")?;
    fields
        .cues
        .iter()
        .try_for_each(|cue| text(cue, 160, "cues"))?;
    let topics = fields.topics.unwrap_or_default();
    count(topics.len(), 0, 3, "", "topics")?;
    topics
        .iter()
        .try_for_each(|topic| text(topic, 64, "topics"))?;
    if let Some(applies_when) = fields.applies_when {
        text(applies_when, 300, "appliesWhen")?;
    }
    count(fields.sources.len(), 1, 12, "", "sources")?;
    for (index, source) in fields.sources.iter().enumerate() {
        let path = join("sources", &index.to_string());
        check_evidence(source).map_err(|issue| Issue::at(&path, &issue.path, issue.message))?;
    }
    if let Some(expires_at) = fields.expires_at {
        timestamp(expires_at, "expiresAt")?;
    }
    if let Some(entry) = fields.dictionary {
        entry.validate("dictionary")?;
        let origin = entry.source.is_none() && entry.revision.is_none();
        ensure(origin, "", "dictionary", "Unrecognized key")?;
        let named = fields.key.strip_prefix("dictionary/") == Some(entry.id.as_str());
        let message = "dictionary records require kind vocabulary and key dictionary/<id>";
        ensure(named && fields.kind == "vocabulary", "", "", message)?;
    }
    let from_user = fields
        .sources
        .iter()
        .any(|source| source.role == MemoryRole::User);
    let personal = matches!(fields.kind, "preference" | "lesson");
    ensure(
        from_user || !personal,
        "",
        "",
        "preferences and lessons require user evidence",
    )
}

/// Checks a record that is about to be saved and trims its dictionary entry.
pub fn check_memory_write(write: &mut MemoryWrite) -> Result<(), Issue> {
    check_fields(fields!(write))?;
    let known = write
        .sources
        .iter()
        .all(|source| source.role != MemoryRole::Legacy);
    ensure(
        known,
        "",
        "",
        "legacy evidence is only accepted during migration",
    )
}

/// Checks a record from the disk and trims its dictionary entry.
pub fn check_memory_record(record: &mut MemoryRecord) -> Result<(), Issue> {
    check_fields(fields!(record))?;
    text(&record.id, 256, "id")?;
    ensure(
        record.revision > 0,
        "",
        "revision",
        "Too small: expected at least 1",
    )?;
    timestamp(&record.created_at, "createdAt")?;
    timestamp(&record.updated_at, "updatedAt")
}

/// Checks the target of forgetting.
pub(super) fn check_target(id: &str, expected_revision: u64) -> Result<(), Issue> {
    opt_len(&Some(id.to_owned()), 1, 256, "", "id")?;
    let positive = expected_revision > 0;
    ensure(
        positive,
        "",
        "expectedRevision",
        "Too small: expected at least 1",
    )
}
