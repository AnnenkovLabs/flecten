//! How the events of a chat reach its journal, its clients and the bar of the task.

use std::sync::{Arc, Mutex};

use fl_base::Error;
use fl_events::Event;
use fl_events::event::ErrorEvent;
use fl_ports::{PersistEvent, ProbeInput};
use fl_session::{EventBus, SessionPersistence, is_persistent_event};

use crate::mailbox::lock;
use crate::task_progress::{Estimated, TaskTracker};

/// Only the steps of a chat tell events, which keeps their order.
pub(crate) struct Outlet {
    pub bus: EventBus,
    pub persistence: SessionPersistence,
    pub tracker: Arc<Mutex<TaskTracker>>,
}

impl Outlet {
    /// `on_error` hears of a failed write.
    pub fn new(
        on_event: Option<PersistEvent>,
        on_error: Arc<dyn Fn(Error) + Send + Sync>,
        tracker: Arc<Mutex<TaskTracker>>,
    ) -> Self {
        Self {
            bus: EventBus::default(),
            persistence: SessionPersistence::new(on_event, None, on_error),
            tracker,
        }
    }

    pub fn publish(&self, event: &Event) {
        if is_persistent_event(event) {
            self.persistence.event(event.clone());
        }
        self.bus.emit(event);
    }

    /// Changes the bar of the task and tells its new snapshots.
    pub fn track(&self, change: impl FnOnce(&mut TaskTracker)) {
        let shown = {
            let mut tracker = lock(&self.tracker);
            change(&mut tracker);
            tracker.take_shown()
        };
        for event in &shown {
            self.publish(event);
        }
    }

    /// Shows an error that belongs to no run.
    pub fn report(&self, session_id: &str, code: &str, error: &Error) {
        let error = ErrorEvent {
            code: code.to_owned(),
            message: error.message.clone(),
            ..ErrorEvent::default()
        };
        self.bus.emit(&Event::new(session_id, error.into()));
    }
}

/// Takes the served requests of a session as occasions to ask how far the task is.
pub(crate) fn progress_probe(
    tracker: Arc<Mutex<TaskTracker>>,
    accept: Arc<dyn Fn(Estimated) + Send + Sync>,
) -> Arc<dyn Fn(ProbeInput) + Send + Sync> {
    Arc::new(move |input| {
        let accept = accept.clone();
        lock(&tracker).probe(input, Box::new(move |answer| accept(answer)));
    })
}
