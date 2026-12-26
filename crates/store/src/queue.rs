//! The messages of a chat that wait for a run, kept in `queue.json`.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use fl_base::fs::{read_text, sync_directory, write_atomic_sync};
use fl_base::paths::session_paths;
use fl_base::{BoxFuture, Error, Result, json, task};
use fl_events::queue::{QueueItemState, SerializedQueue};
use fl_events::{Event, EventKind, Validate};

use crate::events::pick_events;

const MAX_QUEUE: u64 = 256 * 1024 * 1024;

/// The saved queue of a session, or nothing when there is none or it cannot be read.
pub fn load_queue(cwd: &Path, session_id: &str) -> Option<SerializedQueue> {
    let path = session_paths(cwd, session_id).ok()?.queue;
    let text = read_text(&path, MAX_QUEUE).ok()?;
    let mut queue: SerializedQueue = json::parse_as(&text).ok()?;
    queue.validate("").ok()?;
    Some(queue)
}

/// Replaces the saved queue in one step; an empty one leaves no file.
pub fn save_queue(
    cwd: &Path,
    session_id: &str,
    queue: SerializedQueue,
) -> BoxFuture<'static, Result<()>> {
    let (cwd, session_id) = (cwd.to_owned(), session_id.to_owned());
    task::blocking(
        "queue save",
        Box::new(move || {
            let paths = session_paths(&cwd, &session_id)?;
            if !queue.items.is_empty() {
                let mut text = serde_json::to_string(&queue)?;
                text.push('\n');
                return write_atomic_sync(&paths.queue, text.as_bytes(), None);
            }
            match fs::remove_file(&paths.queue) {
                Ok(()) => sync_directory(&paths.session),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                Err(error) => Err(Error::file("remove", &paths.queue, error)),
            }
        }),
    )
}

/// The queue for a chat that opens again. Messages that the journal shows as delivered are gone
/// and one that was on its way waits again, so nothing is lost and nothing goes twice.
pub fn restored_queue(
    cwd: &Path,
    session_id: &str,
) -> BoxFuture<'static, Result<Option<SerializedQueue>>> {
    let (cwd, session_id) = (cwd.to_owned(), session_id.to_owned());
    task::blocking(
        "queue restore",
        Box::new(move || {
            let saved = load_queue(&cwd, &session_id).filter(|queue| !queue.items.is_empty());
            let Some(mut queue) = saved else {
                return Ok(None);
            };
            let delivered = delivered_ids(&cwd, &session_id)?;
            queue.items.retain(|item| !delivered.contains(&item.id));
            for item in &mut queue.items {
                item.dispatched_at = None;
                if item.state == QueueItemState::Sending {
                    item.state = QueueItemState::Pending;
                }
            }
            Ok((!queue.items.is_empty()).then_some(queue))
        }),
    )
}

/// Ids of the queued messages that reached the model. Those of a Worker are in the journal of its
/// chat too.
fn delivered_ids(cwd: &Path, session_id: &str) -> Result<HashSet<String>> {
    let mut ids = HashSet::new();
    const KEY: &[u8] = b"\"queueId\"";
    let has_id = |line: &[u8]| line.windows(KEY.len()).any(|part| part == KEY);
    let own = |kind: &str, line: &[u8]| {
        matches!(kind, "session.started" | "steer.applied") && has_id(line)
    };
    let journal = session_paths(cwd, session_id)?.events;
    pick_events(&journal, &own, &mut |envelope| {
        ids.extend(queue_id(envelope.event))
    })?;

    if let Some(parent) = session_id.strip_suffix("_worker") {
        let journal = session_paths(cwd, parent)?.events;
        let nested = |kind: &str, line: &[u8]| kind == "worker.event" && has_id(line);
        pick_events(&journal, &nested, &mut |envelope| {
            if let EventKind::WorkerEvent { event } = envelope.event.kind {
                ids.extend(queue_id(*event));
            }
        })?;
    }
    Ok(ids)
}

fn queue_id(event: Event) -> Option<String> {
    let id = match event.kind {
        EventKind::SessionStarted(started) => started.queue_id,
        EventKind::SteerApplied(steer) => steer.queue_id,
        _ => None,
    };
    id.filter(|id| !id.is_empty())
}
