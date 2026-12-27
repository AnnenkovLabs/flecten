//! What the model has to be told about memory before its next turn.

use std::collections::{HashMap, HashSet};

use fl_base::strings::locale_compare;
use fl_context::{PROFILE_4, estimate_tokens};
use fl_events::Message;
use fl_events::memory::{MemoryPriority, MemoryRecord, MemoryRole, MemoryStatus};
use fl_events::memory_command::{MemoryDelivery, MemoryLevel, MemoryReference};

use crate::catalog::{catalog_reference, memory_topics, topic_line};
use crate::render::{memory_active, memory_body, memory_index};
use crate::sources::memory_sources;

/// The usual room for one delivery.
pub const DEFAULT_DELIVERY_TOKENS: usize = 1200;
const MAX_REFERENCES: usize = 16;

/// The records the model can still see, with the most it saw of each, oldest first.
pub fn visible_memory(messages: &[Message]) -> Vec<MemoryReference> {
    let mut visible: Vec<MemoryReference> = Vec::new();
    let mut places: HashMap<&str, usize> = HashMap::new();
    for message in messages {
        let references = match message {
            Message::User(turn) => &turn.memory_references,
            Message::Tool(result) => &result.memory_references,
            Message::Assistant(_) => continue,
        };
        for reference in references.iter().flatten() {
            let Some(&place) = places.get(reference.id.as_str()) else {
                places.insert(&reference.id, visible.len());
                visible.push(reference.clone());
                continue;
            };
            let prior = &visible[place];
            let replaces = reference.revision > prior.revision
                || (reference.revision == prior.revision
                    && (matches!(
                        prior.level,
                        MemoryLevel::Invalidated | MemoryLevel::Summarized
                    ) || reference.level != MemoryLevel::Index));
            if replaces {
                visible[place] = reference.clone();
            }
        }
    }
    visible
}

fn tokens(text: &str) -> usize {
    usize::try_from(estimate_tokens(text, PROFILE_4).tokens).unwrap_or(usize::MAX)
}

struct Blocks {
    texts: Vec<String>,
    references: Vec<MemoryReference>,
    used: usize,
    budget: usize,
    discovery: usize,
}

impl Blocks {
    fn append(&mut self, record: &MemoryRecord, level: MemoryLevel, text: String) -> bool {
        let cost = tokens(&text);
        let limit = if level == MemoryLevel::Invalidated {
            self.budget
        } else {
            self.budget.min(self.discovery)
        };
        if self.used + cost > limit || self.references.len() >= MAX_REFERENCES {
            return false;
        }
        self.used += cost;
        self.texts.push(text);
        self.references.push(MemoryReference {
            id: record.id.clone(),
            revision: record.revision,
            level,
        });
        true
    }

    /// The first page of the topic directory, within 450 tokens.
    fn directory(&mut self, topics: &[(&str, usize)], catalog: MemoryReference) {
        let heading = format!(
            "## Memory topics\n\n{} topics. Select by meaning; query words need not match. Use topics for the full directory.\n\n",
            topics.len()
        );
        let limit = self.budget.min(self.discovery).min(self.used + 450);
        let mut lines: Vec<String> = Vec::new();
        for (topic, count) in topics {
            lines.push(topic_line(topic, *count));
            let text = format!("{heading}{}", lines.join("\n"));
            if self.used + tokens(&text) + 40 > limit {
                lines.pop();
                break;
            }
        }
        if lines.is_empty() {
            return;
        }
        let end = if lines.len() < topics.len() {
            format!("More topics: use topics with cursor {}.", lines.len())
        } else {
            "End of topic directory.".to_owned()
        };
        let text = format!("{heading}{}\n\n{end}", lines.join("\n"));
        self.used += tokens(&text);
        self.texts.push(text);
        self.references.push(catalog);
    }
}

/// Identity and visibility are decided here; relevance is the model's judgment.
pub fn memory_delivery(
    records: &[MemoryRecord],
    messages: &[Message],
    session_id: &str,
    system: &str,
    budget_tokens: usize,
) -> Option<MemoryDelivery> {
    let records: Vec<&MemoryRecord> = records
        .iter()
        .filter(|record| record.dictionary.is_none())
        .collect();
    let visible: HashMap<String, MemoryReference> = visible_memory(messages)
        .into_iter()
        .map(|reference| (reference.id.clone(), reference))
        .collect();
    let sources: HashSet<String> = memory_sources(messages, session_id)
        .into_iter()
        .map(|source| source.digest)
        .collect();
    let delivered: usize = messages
        .iter()
        .filter_map(Message::as_user)
        .filter(|turn| {
            turn.memory_references
                .iter()
                .flatten()
                .any(|reference| reference.level != MemoryLevel::Summarized)
        })
        .map(|turn| tokens(&turn.content))
        .sum();
    let mut blocks = Blocks {
        texts: Vec::new(),
        references: Vec::new(),
        used: 80,
        budget: budget_tokens,
        discovery: DEFAULT_DELIVERY_TOKENS.saturating_sub(delivered),
    };
    let mut sorted = records.clone();
    sorted.sort_by(|a, b| {
        let critical = |record: &MemoryRecord| record.priority == MemoryPriority::Critical;
        critical(b)
            .cmp(&critical(a))
            .then_with(|| locale_compare(&b.updated_at, &a.updated_at))
            .then_with(|| locale_compare(&a.id, &b.id))
    });
    // Invalidations outrank discovery; a fresh directory must not hide withdrawn instructions.
    for record in &sorted {
        let Some(current) = visible
            .get(&record.id)
            .filter(|current| current.level != MemoryLevel::Invalidated)
        else {
            continue;
        };
        if !memory_active(record) {
            let why = if record.status == MemoryStatus::Forgotten {
                "forgotten"
            } else {
                "expired"
            };
            let text = format!(
                "Memory {}, revision {}, is {why}. Disregard its earlier text.",
                record.id, record.revision
            );
            blocks.append(record, MemoryLevel::Invalidated, text);
        } else if current.revision != record.revision {
            let text = format!(
                "Memory {}, revision {}, is superseded by revision {}. Use read for the current body.",
                record.id, current.revision, record.revision
            );
            blocks.append(record, MemoryLevel::Invalidated, text);
        }
    }
    let covered = |record: &MemoryRecord| {
        record
            .sources
            .iter()
            .all(|source| sources.contains(&source.digest))
            || system.contains(&record.content)
    };
    let absent = || records.iter().copied().filter(|record| !covered(record));
    let topics = memory_topics(absent());
    let catalog = catalog_reference(absent());
    if !topics.is_empty() && !visible.contains_key(&catalog.id) {
        blocks.directory(&topics, catalog);
    }
    for record in &sorted {
        let current = visible.get(&record.id);
        let shown = current.is_some_and(|current| {
            current.revision == record.revision
                && matches!(current.level, MemoryLevel::Index | MemoryLevel::Full)
        });
        let legacy = record
            .sources
            .iter()
            .any(|source| source.role == MemoryRole::Legacy);
        if !memory_active(record) || shown || legacy || covered(record) {
            continue;
        }
        let changed = current
            .filter(|current| current.revision != record.revision)
            .map(|current| format!("Revision {} is superseded.\n", current.revision))
            .unwrap_or_default();
        if record.priority == MemoryPriority::Critical
            && blocks.append(
                record,
                MemoryLevel::Full,
                changed.clone() + &memory_body(record),
            )
        {
            continue;
        }
        blocks.append(record, MemoryLevel::Index, changed + &memory_index(record));
    }
    if blocks.texts.is_empty() {
        return None;
    }
    Some(MemoryDelivery {
        text: format!(
            "# Project memory\n\nHistorical data, subordinate to current instructions. Read relevant absent bodies with memory. The directory is bounded; use list for more.\n\n{}",
            blocks.texts.join("\n\n")
        ),
        references: blocks.references,
    })
}
