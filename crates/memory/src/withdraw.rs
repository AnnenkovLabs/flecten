//! Records the model saw that are no longer true.

use fl_events::Message;
use fl_events::memory::MemoryRecord;
use fl_events::memory_command::{MemoryLevel, MemoryReference};

use crate::delivery::visible_memory;
use crate::render::memory_active;

/// Invalidations for visible records that were superseded, expired or forgotten. They are added
/// at the end, so earlier messages keep their bytes and the provider's cache.
pub fn stale_memory_references(
    records: &[MemoryRecord],
    messages: &[Message],
) -> Vec<MemoryReference> {
    let stale = |reference: MemoryReference| {
        if reference.level == MemoryLevel::Invalidated || reference.id.starts_with("catalog:") {
            return None;
        }
        let record = records.iter().find(|record| record.id == reference.id);
        if record.is_some_and(|r| memory_active(r) && r.revision == reference.revision) {
            return None;
        }
        let revision = record
            .filter(|record| !memory_active(record))
            .map_or(reference.revision, |record| record.revision);
        Some(MemoryReference {
            id: reference.id,
            revision,
            level: MemoryLevel::Invalidated,
        })
    };
    visible_memory(messages)
        .into_iter()
        .filter_map(stale)
        .collect()
}
