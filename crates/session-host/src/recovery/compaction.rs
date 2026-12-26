//! Compactions that a dead process announced and never ended.

use fl_events::{Event, EventKind};
use fl_proto::compaction::{CompactionReason, CompactionStatus};
use indexmap::IndexMap;

/// The end of each open compaction, so that a reopened chat does not show it as running for ever.
pub(super) fn interrupted_compactions(session_id: &str, events: &[Event]) -> Vec<Event> {
    let mut open = IndexMap::new();
    for stored in events {
        let (event, in_worker) = match &stored.kind {
            EventKind::WorkerEvent { event } => (&**event, true),
            _ => (stored, false),
        };
        match &event.kind {
            EventKind::ContextCompaction(progress) => match progress.status {
                CompactionStatus::Scheduled | CompactionStatus::Started => {
                    open.insert(progress.id.clone(), (event, progress, in_worker));
                }
                _ => {
                    open.shift_remove(&progress.id);
                }
            },
            EventKind::ContextCompacted(compacted) => {
                if let Some(id) = &compacted.id {
                    open.shift_remove(id);
                }
            }
            _ => {}
        }
    }
    let ended = open.into_values().map(|(event, progress, in_worker)| {
        let mut progress = progress.clone();
        progress.status = CompactionStatus::Cancelled;
        progress.reason = Some(CompactionReason::Interrupted);
        let kind = EventKind::ContextCompaction(progress);
        if in_worker {
            let event = Box::new(Event::new(&event.session_id, kind));
            return Event::new(session_id, EventKind::WorkerEvent { event });
        }
        Event::new(session_id, kind)
    });
    ended.collect()
}
