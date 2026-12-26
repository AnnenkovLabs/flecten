//! Handles that end something when they are dropped, and the shapes of common callbacks.

use std::sync::Arc;

use fl_events::{Event, LoopEvent};

/// Runs its closure once, when dropped.
#[must_use = "dropping it ends what it stands for"]
pub struct OnDrop(Option<Box<dyn FnOnce() + Send + Sync>>);

/// A subscription: dropping it unsubscribes.
pub type Subscription = OnDrop;

impl OnDrop {
    /// `end` runs when the handle is dropped.
    pub fn new(end: Box<dyn FnOnce() + Send + Sync>) -> Self {
        Self(Some(end))
    }

    /// A handle that ends nothing.
    pub fn none() -> Self {
        Self(None)
    }

    /// Lets it go on for the rest of the process.
    pub fn forget(mut self) {
        self.0 = None;
    }
}

impl Drop for OnDrop {
    fn drop(&mut self) {
        if let Some(end) = self.0.take() {
            end();
        }
    }
}

/// Receives events of sessions.
pub type EventListener = Arc<dyn Fn(&Event) + Send + Sync>;

/// Where a run puts its own events; the session adds its id and writes them down.
pub type EventSink = Arc<dyn Fn(LoopEvent) + Send + Sync>;

/// Receives text as it arrives.
pub type TextSink = Arc<dyn Fn(&str) + Send + Sync>;
