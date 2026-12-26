//! Records of the first version, which had a text and no evidence.

use fl_base::hash::sha256_hex;
use fl_base::strings::trim;
use fl_base::{Error, Result, utf16};
use fl_events::memory::{MemoryEvidence, MemoryPriority, MemoryRecord, MemoryRole, MemoryStatus};
use serde::Deserialize;
use serde_json::Value;

use super::schema::MemoryFile;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyFile {
    version: u32,
    records: Vec<LegacyRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LegacyRecord {
    id: String,
    text: String,
    #[serde(rename = "kind")]
    _kind: LegacyKind,
    source: LegacySource,
    weight: f64,
    created_at: String,
    updated_at: String,
    tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum LegacyKind {
    Preference,
    Vocabulary,
    Taste,
    AntiPattern,
    Decision,
    Fact,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LegacySource {
    session_id: String,
    message_id: Option<String>,
    path: Option<String>,
}

fn migrated_record(legacy: LegacyRecord) -> MemoryRecord {
    let whole = utf16::head(&legacy.text, 300);
    let blank = trim(whole).is_empty();
    let summary = if blank {
        utf16::head(trim(&legacy.text), 300)
    } else {
        whole
    };
    let source = legacy.source;
    let mut cues = vec!["legacy-unverified".to_owned()];
    cues.extend(legacy.tags);
    cues.truncate(16);
    MemoryRecord {
        key: format!("legacy/{}", sha256_hex(legacy.id.as_bytes())),
        kind: "context".to_owned(),
        summary: summary.to_owned(),
        reason: "Legacy memory has no verified source. Verify it before using or promoting it."
            .to_owned(),
        cues,
        topics: None,
        applies_when: None,
        dictionary: None,
        priority: MemoryPriority::Normal,
        sources: vec![MemoryEvidence {
            session_id: source.session_id,
            role: MemoryRole::Legacy,
            quote: utf16::head(&legacy.text, 4_000).to_owned(),
            digest: sha256_hex(legacy.text.as_bytes()),
            reference: source
                .message_id
                .or(source.path)
                .unwrap_or_else(|| legacy.id.clone()),
        }],
        expires_at: None,
        content: legacy.text,
        id: legacy.id,
        revision: 1,
        status: MemoryStatus::Active,
        created_at: legacy.created_at,
        updated_at: legacy.updated_at,
    }
}

/// Reads a file of the first version. Its records stay readable, but nothing vouches for them.
pub(super) fn migrated(value: Value) -> Result<MemoryFile> {
    let legacy = fl_base::json::from_value::<LegacyFile>(value).ok();
    let valid = legacy.filter(|file| {
        let weighed = |record: &LegacyRecord| (0.0..=1.0).contains(&record.weight);
        file.version == 1
            && file
                .records
                .iter()
                .all(|record| record.tags.len() <= 16 && weighed(record))
    });
    let records = valid.map(|file| file.records.into_iter().map(migrated_record).collect());
    records
        .map(|records| MemoryFile {
            records,
            ..MemoryFile::empty()
        })
        .filter(|file| file.clone().check().is_ok())
        .ok_or_else(|| Error::invalid("Memory file is invalid; the original file was preserved"))
}
