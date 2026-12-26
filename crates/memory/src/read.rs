//! The `read` operation: whole records, within a limit for a batch.

use std::collections::HashSet;

use fl_base::{Error, Result};
use fl_context::{PROFILE_4, estimate_tokens};
use fl_events::memory::MemoryRecord;
use fl_events::memory_command::{MemoryLevel, MemoryReference};
use fl_events::{Message, ToolResult};
use serde_json::json;

use crate::delivery::visible_memory;
use crate::render::{memory_active, memory_body};
use crate::sources::memory_sources;

const BATCH_TOKENS: u64 = 6000;

/// Full coverage is acknowledged only for bodies that are in the bounded output.
pub fn read_memories(
    records: &[MemoryRecord],
    ids: &[String],
    messages: &[Message],
    session_id: &str,
    system: &str,
) -> Result<ToolResult> {
    let mut selected: Vec<&MemoryRecord> = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        if ids[..index].contains(id) {
            continue;
        }
        let record = records.iter().find(|record| record.id == *id);
        let Some(record) = record.filter(|record| memory_active(record)) else {
            return Err(Error::invalid(format!(
                "Memory {id} is absent, expired or forgotten. Use list for current records."
            )));
        };
        selected.push(record);
    }
    let sources: HashSet<String> = memory_sources(messages, session_id)
        .into_iter()
        .map(|source| source.digest)
        .collect();
    let visible = visible_memory(messages);
    let mut blocks: Vec<String> = Vec::new();
    let mut references = Vec::new();
    let mut deferred: Vec<&str> = Vec::new();
    let mut used = 0;
    for &record in &selected {
        let full = visible.iter().any(|prior| {
            prior.id == record.id
                && prior.revision == record.revision
                && prior.level == MemoryLevel::Full
        });
        let covered = record
            .sources
            .iter()
            .all(|source| sources.contains(&source.digest))
            || system.contains(&record.content);
        let text = if covered {
            format!(
                "Memory {} is covered by source evidence or project instructions already in context. Use that source instead of duplicating it.",
                record.id
            )
        } else if full {
            format!(
                "Memory {}, revision {}, is already fully visible. Use its existing text.",
                record.id, record.revision
            )
        } else {
            let body = memory_body(record);
            let cost = estimate_tokens(&body, PROFILE_4).tokens;
            // shortcut: one large body is bounded only by the tool-output limit.
            if selected.len() > 1 && used + cost > BATCH_TOKENS {
                deferred.push(&record.id);
                continue;
            }
            references.push(MemoryReference {
                id: record.id.clone(),
                revision: record.revision,
                level: MemoryLevel::Full,
            });
            body
        };
        used += estimate_tokens(&text, PROFILE_4).tokens;
        blocks.push(text);
    }
    if !deferred.is_empty() {
        blocks.push(format!(
            "Batch output limit reached. Read these separately: {}.",
            deferred.join(", ")
        ));
    }
    let mut result = ToolResult::ok(blocks.join("\n\n"));
    result.data = Some(json!({ "memoryReferences": references }));
    Ok(result)
}
