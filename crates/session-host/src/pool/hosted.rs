//! One open session and what the pool knows of all of them.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use fl_ports::{SessionHandle, Subscription};
use indexmap::IndexMap;

/// The handle of a session with its place among the others.
pub(super) struct Hosted {
    pub(super) handle: Arc<dyn SessionHandle>,
    /// When it was made or came to the front, counted over all sessions.
    used: AtomicU64,
    closed: AtomicBool,
    /// Lives as long as the handle, so the end of a session is still told.
    pub(super) events: OnceLock<Subscription>,
}

impl Hosted {
    pub(super) fn new(handle: Arc<dyn SessionHandle>) -> Self {
        Self {
            handle,
            used: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            events: OnceLock::new(),
        }
    }

    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }

    pub(super) fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }

    /// Whether an internal run would be refused: a run goes on or messages are queued.
    pub(super) fn refuses_internal(&self) -> bool {
        self.handle.is_running() || self.handle.peek().queue > 0
    }

    pub(super) fn is_idle(&self) -> bool {
        let peek = self.handle.peek();
        !self.handle.is_busy()
            && !peek.running
            && peek.queue == 0
            && peek.approvals == 0
            && peek.jobs == 0
    }
}

/// A run that counts against the limit until its session tells that it is busy.
pub(super) struct Slot {
    pub(super) id: u64,
    pub(super) session: Option<String>,
    pub(super) hosted: Option<Arc<Hosted>>,
}

/// Never call a handle while this is locked: it may be waiting to tell an event.
#[derive(Default)]
pub(super) struct Sessions {
    pub(super) by_id: IndexMap<String, Arc<Hosted>>,
    pub(super) focused: Option<Arc<Hosted>>,
    /// Made for a new chat that has not started yet.
    pub(super) fresh: Option<Arc<Hosted>>,
    /// Number of commands on their way, by session.
    pub(super) in_flight: HashMap<String, usize>,
    /// Sessions whose history is being changed.
    pub(super) editing: HashSet<String>,
    pub(super) live_runs: usize,
    pub(super) slots: Vec<Slot>,
    /// The recovery in progress and the sessions the user touched since it began.
    pub(super) recovery: Option<(u64, HashSet<String>)>,
    /// Times that summaries asked for a run, while somebody answers them.
    pub(super) wakes: Option<u64>,
    pub(super) disposed: bool,
    counter: u64,
}

impl Sessions {
    pub(super) fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    pub(super) fn mark_used(&mut self, hosted: &Hosted) {
        hosted.used.store(self.next(), Ordering::Relaxed);
    }

    pub(super) fn focus(&mut self, hosted: &Arc<Hosted>) {
        self.mark_used(hosted);
        if !hosted.is_closed() {
            self.focused = Some(Arc::clone(hosted));
        }
    }

    /// Makes a session known by its id, unless another handle has the id.
    pub(super) fn register(&mut self, id: &str, hosted: &Arc<Hosted>) {
        if !hosted.is_closed() && !self.by_id.contains_key(id) {
            self.by_id.insert(id.into(), Arc::clone(hosted));
        }
    }

    /// Every open handle once, also those without a session yet.
    pub(super) fn all(&self) -> Vec<Arc<Hosted>> {
        let mut all: Vec<_> = self.by_id.values().cloned().collect();
        for hosted in self.focused.iter().chain(&self.fresh) {
            if !all.iter().any(|known| Arc::ptr_eq(known, hosted)) {
                all.push(Arc::clone(hosted));
            }
        }
        all
    }

    /// Remembers that the user did something with the session, for a recovery in progress.
    pub(super) fn touch(&mut self, id: &str) {
        if let Some((_, touched)) = &mut self.recovery {
            touched.insert(id.into());
        }
    }

    /// Takes a session out and marks its handle closed.
    pub(super) fn remove(&mut self, id: &str) -> Option<Arc<Hosted>> {
        let hosted = self.by_id.shift_remove(id)?;
        hosted.close();
        for place in [&mut self.focused, &mut self.fresh] {
            if place
                .as_ref()
                .is_some_and(|known| Arc::ptr_eq(known, &hosted))
            {
                *place = None;
            }
        }
        Some(hosted)
    }

    /// Whether an idle session may be closed to save memory.
    pub(super) fn may_close(&self, id: &str, hosted: &Arc<Hosted>) -> bool {
        !self.in_flight.contains_key(id)
            && !self.editing.contains(id)
            && !self
                .focused
                .as_ref()
                .is_some_and(|focused| Arc::ptr_eq(focused, hosted))
            && self
                .by_id
                .get(id)
                .is_some_and(|known| Arc::ptr_eq(known, hosted))
    }

    pub(super) fn leave_flight(&mut self, id: &str) {
        if let Some(count) = self.in_flight.get_mut(id) {
            *count -= 1;
            if *count == 0 {
                self.in_flight.remove(id);
            }
        }
    }
}
