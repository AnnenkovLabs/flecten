//! Gives the events of all sessions to the listeners, in the order of their numbers.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_events::Event;
use fl_ports::{JournalReplay, StampedEvent, StampedListener, Subscription};
use fl_store::pages::KnownSecrets;

use crate::EventJournal;

pub(super) struct EventStream {
    outbox: Mutex<Outbox>,
    listeners: Mutex<Listeners>,
}

struct Outbox {
    journal: EventJournal,
    waiting: VecDeque<StampedEvent>,
    /// A thread gives events out and takes what waits when it is done.
    sending: bool,
}

#[derive(Default)]
struct Listeners {
    next: u64,
    all: Arc<Vec<(u64, StampedListener)>>,
}

impl EventStream {
    pub(super) fn new(secrets: KnownSecrets) -> Arc<Self> {
        let outbox = Outbox {
            journal: EventJournal::new(secrets),
            waiting: VecDeque::new(),
            sending: false,
        };
        Arc::new(Self {
            outbox: Mutex::new(outbox),
            listeners: Mutex::default(),
        })
    }

    /// Listeners may publish, subscribe and unsubscribe while they are called.
    pub(super) fn publish(&self, event: Event) {
        let mut outbox = lock(&self.outbox);
        let accepted = outbox.journal.accept(event);
        outbox.waiting.extend(accepted);
        if outbox.sending {
            return;
        }
        outbox.sending = true;
        while let Some(event) = outbox.waiting.pop_front() {
            drop(outbox);
            let listeners = Arc::clone(&lock(&self.listeners).all);
            for (_, listener) in listeners.iter() {
                // A failing listener must not take the events from the others.
                let _ = catch_unwind(AssertUnwindSafe(|| listener(&event)));
            }
            outbox = lock(&self.outbox);
        }
        outbox.sending = false;
    }

    pub(super) fn subscribe(self: &Arc<Self>, listener: StampedListener) -> Subscription {
        let mut listeners = lock(&self.listeners);
        let id = listeners.next;
        listeners.next += 1;
        Arc::make_mut(&mut listeners.all).push((id, listener));
        let stream = Arc::downgrade(self);
        Subscription::new(Box::new(move || {
            if let Some(stream) = stream.upgrade() {
                Arc::make_mut(&mut lock(&stream.listeners).all).retain(|(known, _)| *known != id);
            }
        }))
    }

    pub(super) fn replay(&self, session_id: &str) -> JournalReplay {
        lock(&self.outbox).journal.replay(session_id)
    }

    pub(super) fn forget(&self, session_id: &str) {
        lock(&self.outbox).journal.forget(session_id);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
