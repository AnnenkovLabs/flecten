//! Tells everything that happens in a session to those who listen.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use fl_events::Event;
use fl_ports::{EventListener, OnDrop, Subscription};

/// The listeners of a session. Cloning gives the same ones.
#[derive(Clone, Default)]
pub struct EventBus(Arc<Mutex<Listeners>>);

#[derive(Default)]
struct Listeners {
    next: u64,
    by_id: BTreeMap<u64, EventListener>,
}

impl EventBus {
    /// Calls `listener` with every event until the handle is dropped.
    pub fn subscribe(&self, listener: EventListener) -> Subscription {
        let id = {
            let mut listeners = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            listeners.next += 1;
            let id = listeners.next;
            listeners.by_id.insert(id, listener);
            id
        };
        let bus = Arc::downgrade(&self.0);
        OnDrop::new(Box::new(move || {
            if let Some(bus) = bus.upgrade() {
                let gone = bus
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .by_id
                    .remove(&id);
                // What a listener holds may end a subscription in turn.
                drop(gone);
            }
        }))
    }

    /// Tells the event to every listener in the order they came.
    pub fn emit(&self, event: &Event) {
        let listeners: Vec<EventListener> = {
            let listeners = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            listeners.by_id.values().cloned().collect()
        };
        for listener in listeners {
            listener(event);
        }
    }
}
