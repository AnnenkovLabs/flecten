use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::paths::parse_cursor;

use super::Workspace;
use super::state::State;
use crate::event_ring::RingEntry;
use crate::wire::{ResumeFailure, ResumeOutcome};

/// The connection of one client. The workspace calls it while it is locked: a sink only queues what
/// it gets and never calls the workspace back.
pub trait WorkspaceSink: Send + Sync {
    /// The first call: where the stream starts and what it missed.
    fn open(&self, start: &Resumption) {
        let _ = start;
    }
    fn deliver(&self, entry: &RingEntry);
    /// See `Workspace::live`.
    fn live(&self, line: &str, level: bool) {
        let _ = (line, level);
    }
    /// The workspace was closed: end the connection. `restarting` says that it comes back.
    fn close(&self, restarting: bool);
}

/// What a returning stream missed, or why it has to reload state instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resumption {
    /// Cursor of the newest message.
    pub cursor: u64,
    pub outcome: ResumeOutcome,
    pub entries: Vec<RingEntry>,
}

/// One attached connection.
pub struct Stream {
    client_id: String,
    local: bool,
    sink: Arc<dyn WorkspaceSink>,
    attached: AtomicBool,
    on_detach: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Stream {
    /// The client that holds the connection. One client may have several.
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Whether it is an open connection of this computer, not of a paired device.
    pub fn is_local(&self) -> bool {
        self.local && self.attached.load(Ordering::SeqCst)
    }

    /// Runs `end` once the connection is gone, at once when it already is. It replaces the previous
    /// one, which then never runs.
    pub fn on_detach(&self, end: Box<dyn FnOnce() + Send>) {
        let mut slot = self
            .on_detach
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.attached.load(Ordering::SeqCst) {
            *slot = Some(end);
        } else {
            drop(slot);
            end();
        }
    }

    pub(super) fn sink(&self) -> &Arc<dyn WorkspaceSink> {
        &self.sink
    }

    fn detached(&self) {
        let end = {
            let mut slot = self
                .on_detach
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            self.attached.store(false, Ordering::SeqCst);
            slot.take()
        };
        if let Some(end) = end {
            end();
        }
    }
}

/// Keeps a stream attached; dropping it is `detach(false)`.
pub struct Attachment {
    workspace: Arc<Workspace>,
    stream: Arc<Stream>,
    released: bool,
}

impl Attachment {
    /// The stream, to send commands with.
    pub fn stream(&self) -> &Arc<Stream> {
        &self.stream
    }

    /// Removes the stream. `released` says the client let go on purpose, so a `clients` runtime stops
    /// at once instead of waiting for it to come back.
    pub fn detach(mut self, released: bool) {
        self.released = released;
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        self.workspace
            .lock()
            .streams
            .retain(|stream| !Arc::ptr_eq(stream, &self.stream));
        self.stream.detached();
        self.workspace.release(self.released);
    }
}

impl Workspace {
    /// Adds a stream. `after` is the cursor the client saw last, when it continues an earlier
    /// connection: `sink.open` tells it what it missed, and nothing falls in between.
    pub fn attach(
        self: &Arc<Self>,
        client_id: &str,
        local: bool,
        after: Option<&str>,
        sink: Arc<dyn WorkspaceSink>,
    ) -> Attachment {
        let stream = Arc::new(Stream {
            client_id: client_id.to_owned(),
            local,
            sink,
            attached: AtomicBool::new(true),
            on_detach: Mutex::new(None),
        });
        let mut state = self.lock();
        stream.sink.open(&self.resumption(&state, after, client_id));
        // The upgrade of a connection takes a moment, and the workspace may have ended in it.
        if state.closed {
            stream.sink.close(false);
        }
        state.streams.push(Arc::clone(&stream));
        state.leases += 1;
        state.idle = None;
        drop(state);
        Attachment {
            workspace: Arc::clone(self),
            stream,
            released: false,
        }
    }

    fn resumption(&self, state: &State, after: Option<&str>, client_id: &str) -> Resumption {
        let fresh = |reason| (ResumeOutcome::Fresh(reason), Vec::new());
        let (outcome, entries) = match after.map(parse_cursor) {
            None => fresh(None),
            Some(None) => fresh(Some(ResumeFailure::InvalidCursor)),
            Some(Some((epoch, _))) if epoch != self.options.epoch => {
                fresh(Some(ResumeFailure::EpochChanged))
            }
            Some(Some((_, cursor))) => match state.ring.after(cursor, Some(client_id)) {
                Some(entries) => (ResumeOutcome::Resumed, entries),
                None => fresh(Some(ResumeFailure::CursorExpired)),
            },
        };
        Resumption {
            cursor: state.ring.head(),
            outcome,
            entries,
        }
    }
}
