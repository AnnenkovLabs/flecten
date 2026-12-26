//! Words with agreed meanings: entries, category files and the snapshot the window shows.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::{count, datetime, ensure, join, len, opt_len, opt_trimmed, read, trimmed, url};
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(DictionarySource { Public = "public", Local = "local" });

/// An entry; a record is an entry that also has `source` (and maybe `revision`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DictionaryEntry {
    pub id: String,
    pub term: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub definition: String,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clarification: Option<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<DictionarySource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
}

/// An entry with its origin.
pub type DictionaryRecord = DictionaryEntry;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DictionaryWrite {
    pub entry: DictionaryEntry,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DictionaryDelete {
    pub id: String,
    pub expected_revision: u64,
}

/// One category file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DictionaryCategory {
    pub schema_version: u64,
    pub category: String,
    pub entries: Vec<DictionaryEntry>,
}

/// The list of category files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DictionaryIndex {
    pub schema_version: u64,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DictionarySnapshot {
    pub entries: Vec<DictionaryRecord>,
    pub public_source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// An entry that the prompt mentions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryMatch {
    pub entry: DictionaryRecord,
    pub matched_alias: String,
}

fn slug_chars(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn identifier(text: &mut String, path: &str, key: &str) -> Result<(), Issue> {
    trimmed(text, 1, 80, path, key)?;
    let ok = slug_chars(text) && !text.starts_with('-');
    ensure(ok, path, key, "Use lowercase letters, numbers and hyphens")
}

impl Validate for DictionaryEntry {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        identifier(&mut self.id, path, "id")?;
        trimmed(&mut self.term, 1, 160, path, "term")?;
        count(self.aliases.len(), 0, 128, path, "aliases")?;
        for alias in &mut self.aliases {
            trimmed(alias, 1, 160, path, "aliases")?;
        }
        trimmed(&mut self.definition, 1, 4_000, path, "definition")?;
        identifier(&mut self.category, path, "category")?;
        opt_trimmed(&mut self.clarification, 1, 2_000, path, "clarification")?;
        count(self.sources.len(), 0, 8, path, "sources")?;
        for source in &mut self.sources {
            let parsed = url(source, path, "sources")?;
            len(source, 0, 2_048, path, "sources")?;
            ensure(parsed.scheme() == "https", path, "sources", "Invalid input")?;
        }
        ensure(
            self.revision != Some(0),
            path,
            "revision",
            "Too small: expected at least 1",
        )
    }
}

fn plain(entry: &DictionaryEntry, path: &str) -> Result<(), Issue> {
    ensure(entry.source.is_none(), path, "source", "Unrecognized key")?;
    ensure(
        entry.revision.is_none(),
        path,
        "revision",
        "Unrecognized key",
    )
}

impl DictionaryEntry {
    /// Reads an entry that must not carry an origin.
    pub fn parse(value: Value) -> Result<Self, Issue> {
        let mut entry: Self = read(value)?;
        plain(&entry, "")?;
        entry.validate("")?;
        Ok(entry)
    }

    /// Reads a record, which must name its origin.
    pub fn parse_record(value: Value) -> Result<Self, Issue> {
        let mut entry: Self = read(value)?;
        ensure(entry.source.is_some(), "", "source", "Required")?;
        entry.validate("")?;
        Ok(entry)
    }
}

impl Validate for DictionaryWrite {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let at = join(path, "entry");
        plain(&self.entry, &at)?;
        self.entry.validate(&at)
    }
}

impl Validate for DictionaryDelete {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        identifier(&mut self.id, path, "id")?;
        ensure(
            self.expected_revision >= 1,
            path,
            "expectedRevision",
            "Too small: expected at least 1",
        )
    }
}

impl Validate for DictionaryCategory {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.schema_version == 1,
            path,
            "schemaVersion",
            "Invalid input: expected 1",
        )?;
        identifier(&mut self.category, path, "category")?;
        count(self.entries.len(), 0, 2_000, path, "entries")?;
        let at = join(path, "entries");
        self.entries
            .iter()
            .try_for_each(|entry| plain(entry, &at))?;
        self.entries.validate(&at)?;
        let own = self
            .entries
            .iter()
            .all(|entry| entry.category == self.category);
        ensure(
            own,
            path,
            "",
            "Every entry must belong to the declared category",
        )?;
        let ids: HashSet<&str> = self.entries.iter().map(|entry| entry.id.as_str()).collect();
        ensure(
            ids.len() == self.entries.len(),
            path,
            "",
            "Duplicate dictionary entry id",
        )
    }
}

impl Validate for DictionaryIndex {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.schema_version == 1,
            path,
            "schemaVersion",
            "Invalid input: expected 1",
        )?;
        count(self.categories.len(), 1, 40, path, "categories")?;
        for name in &mut self.categories {
            trimmed(name, 1, 100, path, "categories")?;
            let ok = name
                .strip_suffix(".json")
                .is_some_and(|stem| !stem.is_empty() && slug_chars(stem));
            ensure(ok, path, "categories", "Expected a category JSON filename")?;
        }
        let names: HashSet<&String> = self.categories.iter().collect();
        ensure(
            names.len() == self.categories.len(),
            path,
            "",
            "Duplicate dictionary category filename",
        )
    }
}

impl Validate for DictionarySnapshot {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.entries.len(), 0, 5_500, path, "entries")?;
        let named = self.entries.iter().all(|entry| entry.source.is_some());
        ensure(named, path, "entries", "Every record needs a source")?;
        self.entries.validate(&join(path, "entries"))?;
        url(&mut self.public_source, path, "publicSource")?;
        if let Some(at) = &self.synced_at {
            datetime(at, path, "syncedAt")?;
        }
        opt_len(&self.error, 0, 2_000, path, "error")
    }
}

parsed!(
    DictionaryWrite,
    DictionaryDelete,
    DictionaryCategory,
    DictionaryIndex,
    DictionarySnapshot
);
