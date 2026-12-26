//! The directory of topics, which the model uses to find records by meaning.

use std::collections::HashMap;

use fl_base::hash::sha256_hex;
use fl_base::markdown::markdown_value;
use fl_base::strings::locale_compare;
use fl_events::memory::{MemoryRecord, MemoryRole};
use fl_events::memory_command::{MemoryLevel, MemoryReference};

use crate::render::memory_active;

/// Where a record without a topic is listed.
pub const UNCATEGORIZED_TOPIC: &str = "Uncategorized";

/// The topics the model gave a record.
pub fn record_topics(record: &MemoryRecord) -> Vec<&str> {
    let mut topics: Vec<&str> = Vec::new();
    for topic in record.topics.iter().flatten() {
        if !topics.contains(&topic.as_str()) {
            topics.push(topic);
        }
    }
    if topics.is_empty() {
        topics.push(UNCATEGORIZED_TOPIC);
    }
    topics
}

/// Every topic with the number of its records, in the order of the user's language.
pub fn memory_topics<'a>(
    records: impl IntoIterator<Item = &'a MemoryRecord>,
) -> Vec<(&'a str, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for record in records {
        let legacy = record
            .sources
            .iter()
            .any(|source| source.role == MemoryRole::Legacy);
        if record.dictionary.is_some() || !memory_active(record) || legacy {
            continue;
        }
        for topic in record_topics(record) {
            *counts.entry(topic).or_default() += 1;
        }
    }
    let mut topics: Vec<_> = counts.into_iter().collect();
    topics.sort_by(|a, b| locale_compare(a.0, b.0).then_with(|| a.0.cmp(b.0)));
    topics
}

/// One entry of the topic directory.
pub fn topic_line(topic: &str, count: usize) -> String {
    let topic = markdown_value(topic);
    format!("- {topic}: {count} records. Use list with topic {topic}.")
}

/// Changes whenever a record of the directory does.
pub fn catalog_stamp<'a>(records: impl IntoIterator<Item = &'a MemoryRecord>) -> String {
    let mut identity: Vec<(&str, u64)> = records
        .into_iter()
        .filter(|record| record.dictionary.is_none() && memory_active(record))
        .map(|record| (record.id.as_str(), record.revision))
        .collect();
    identity.sort_by(|a, b| locale_compare(a.0, b.0));
    sha256_hex(serde_json::json!(identity).to_string().as_bytes())
}

/// A reference follows actual context, so clipping and compaction reopen discovery.
pub fn catalog_reference<'a>(
    records: impl IntoIterator<Item = &'a MemoryRecord>,
) -> MemoryReference {
    MemoryReference {
        id: format!("catalog:{}", catalog_stamp(records)),
        revision: 1,
        level: MemoryLevel::Index,
    }
}
