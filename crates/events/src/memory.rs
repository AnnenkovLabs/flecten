//! Records of the project memory.

use fl_proto::dictionary::DictionaryEntry;
use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

/// The usual kinds. A project can introduce its own.
pub const MEMORY_KINDS: [&str; 6] = [
    "preference",
    "lesson",
    "decision",
    "commitment",
    "context",
    "procedure",
];

str_enum!(
    #[derive(Default)]
    MemoryPriority { #[default] Normal = "normal", Critical = "critical" }
);
str_enum!(MemoryRole { User = "user", Tool = "tool", Legacy = "legacy" });
str_enum!(MemoryStatus { Active = "active", Forgotten = "forgotten" });

/// The words a record rests on, and where they were said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MemoryEvidence {
    pub session_id: String,
    pub role: MemoryRole,
    pub quote: String,
    pub digest: String,
    pub reference: String,
}

/// A record to save.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MemoryWrite {
    pub key: String,
    /// A category the model chose.
    pub kind: String,
    pub summary: String,
    pub content: String,
    pub reason: String,
    pub cues: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topics: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applies_when: Option<String>,
    /// Structured vocabulary uses the same durable revision and evidence lifecycle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<DictionaryEntry>,
    pub priority: MemoryPriority,
    pub sources: Vec<MemoryEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

/// A saved record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MemoryRecord {
    pub key: String,
    pub kind: String,
    pub summary: String,
    pub content: String,
    pub reason: String,
    pub cues: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topics: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applies_when: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<DictionaryEntry>,
    pub priority: MemoryPriority,
    pub sources: Vec<MemoryEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    pub id: String,
    pub revision: u64,
    pub status: MemoryStatus,
    pub created_at: String,
    pub updated_at: String,
}

/// A record to forget, at the revision the caller read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MemoryForget {
    pub id: String,
    pub expected_revision: u64,
}

/// Changes that are made together or not at all.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryReconciliation {
    pub save: Vec<MemoryWrite>,
    pub forget: Vec<MemoryForget>,
}

/// The records as they are after a reconciliation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryReconciliationResult {
    pub saved: Vec<MemoryRecord>,
    pub forgotten: Vec<MemoryRecord>,
}
