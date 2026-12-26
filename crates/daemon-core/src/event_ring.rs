use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fl_base::utf16;

/// One message of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingEntry {
    pub cursor: u64,
    /// One JSON document exactly as the runtime wrote it.
    pub line: Arc<str>,
    /// Set on a reply: only the connections of this client see the entry.
    pub client_id: Option<Arc<str>>,
}

impl RingEntry {
    /// Whether the connections of this client see the entry.
    pub fn is_for(&self, client_id: &str) -> bool {
        self.client_id.as_deref().is_none_or(|id| id == client_id)
    }
}

/// How much of the past a workspace keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingLimits {
    pub max_entries: usize,
    /// UTF-16 code units of all retained lines together.
    pub max_chars: usize,
}

pub const DEFAULT_RING_LIMITS: RingLimits = RingLimits {
    max_entries: 5_000,
    max_chars: 16 * 1024 * 1024,
};

/// The recent messages of one workspace, so a connection that dropped continues where it stopped.
/// The ring answers one question honestly: either it still holds everything after a cursor, or it
/// says the cursor is gone and the client reloads state. It never returns a replay with a hole.
pub struct EventRing {
    /// The one sequence of all workspaces of a daemon: the last cursor that was given out.
    cursors: Arc<AtomicU64>,
    limits: RingLimits,
    entries: VecDeque<RingEntry>,
    chars: usize,
    /// Entries at or below this cursor are no longer held.
    floor: u64,
    head: u64,
}

impl EventRing {
    /// An empty ring that starts at the newest cursor of the daemon.
    pub fn new(cursors: Arc<AtomicU64>, limits: RingLimits) -> Self {
        let floor = cursors.load(Ordering::Relaxed);
        Self {
            cursors,
            limits,
            entries: VecDeque::new(),
            chars: 0,
            floor,
            head: floor,
        }
    }

    /// The cursor of the newest message, or the starting point of an empty ring.
    pub fn head(&self) -> u64 {
        self.head
    }

    /// Gives the line the next cursor and keeps it.
    pub fn append(&mut self, line: &str, client_id: Option<&str>) -> RingEntry {
        let entry = RingEntry {
            cursor: self.cursors.fetch_add(1, Ordering::Relaxed) + 1,
            line: line.into(),
            client_id: client_id.map(Arc::from),
        };
        self.head = entry.cursor;
        self.entries.push_back(entry.clone());
        self.chars += utf16::len(line);
        while self.entries.len() > self.limits.max_entries || self.chars > self.limits.max_chars {
            let Some(evicted) = self.entries.pop_front() else {
                break;
            };
            self.chars -= utf16::len(&evicted.line);
            self.floor = evicted.cursor;
        }
        entry
    }

    /// What `client_id` missed after `cursor`, or nothing when the ring no longer covers it.
    pub fn after(&self, cursor: u64, client_id: Option<&str>) -> Option<Vec<RingEntry>> {
        if cursor < self.floor || cursor > self.head {
            return None;
        }
        let missed = self.entries.iter().filter(|entry| {
            entry.cursor > cursor
                && match client_id {
                    Some(id) => entry.is_for(id),
                    None => entry.client_id.is_none(),
                }
        });
        Some(missed.cloned().collect())
    }
}
