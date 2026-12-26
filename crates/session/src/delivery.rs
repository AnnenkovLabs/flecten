//! How the events of a session reach its listeners and its journal: in one order for both.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_events::event::ErrorEvent;
use fl_events::{Event, EventKind};

use crate::Emit;
use crate::hooks::notify_job_hook;
use crate::persistence::is_persistent_event;
use crate::runtime::{Runtime, with};

impl Runtime {
    /// Tells an event after those before it. Any task may call this.
    pub fn emit(&self, event: Event) {
        if matches!(event.kind, EventKind::ContextCompacted(_)) {
            self.subagents.refresh_roster();
        }
        self.post(move |runtime| runtime.deliver(event));
    }

    /// Tells an event now. Only a step of the task may call this.
    pub fn deliver(self: &Arc<Self>, event: Event) {
        if matches!(event.kind, EventKind::SessionStarted(_)) {
            self.subagents.refresh_roster();
        }
        let changed = self.publisher.note(&event);
        self.tell(&event);
        let options = self.options();
        if let Some(budget) = &options.task_budget
            && matches!(event.kind, EventKind::Budget { .. })
        {
            let budget = Box::new(budget.view());
            self.tell(&Event::new(
                &event.session_id,
                EventKind::TaskBudget { budget },
            ));
        }
        let emit: Emit = with(&self.me, |runtime, event| runtime.emit(event));
        notify_job_hook(
            &self.parts.hooks,
            &options.hooks,
            options.modules.as_ref(),
            &options.cwd,
            &event,
            &emit,
        );
        let queue_id = match &event.kind {
            EventKind::SessionStarted(started) => started.queue_id.as_ref(),
            EventKind::SteerApplied(applied) => applied.queue_id.as_ref(),
            _ => None,
        };
        // The journal has the message now, so the queue can let go of it.
        if let Some(id) = queue_id
            && self.state().queue.mark_sent(id).is_ok()
        {
            drop(self.save_queue());
        }
        if changed {
            self.publish();
        }
    }

    fn tell(&self, event: &Event) {
        self.bus.emit(event);
        if is_persistent_event(event) {
            self.persistence.event(event.clone());
        }
    }

    /// Tells the state when it is another one than last time.
    pub fn publish(self: &Arc<Self>) {
        let Some(state) = self.snapshot() else {
            return;
        };
        if self.publisher.take_unpublished() {
            let session_id = state.session_id.clone();
            let state = Box::new(state);
            self.deliver(Event::new(&session_id, EventKind::SessionState { state }));
        }
    }

    /// Without a journal the work would be lost, so the run ends.
    pub fn lost_journal(&self, error: Error) {
        self.post(move |runtime| {
            let active = runtime.state().active.clone();
            if let Some(active) = active {
                active
                    .controller
                    .abort(Error::internal("persistence_failed"));
            }
            let session_id = runtime.state().session_id.clone().unwrap_or_default();
            runtime.bus.emit(&Event::new(
                &session_id,
                EventKind::Error(Box::new(ErrorEvent {
                    code: "log_failed".to_owned(),
                    message: format!("Could not save session: {}", error.message),
                    ..ErrorEvent::default()
                })),
            ));
        });
    }

    /// Writes the queue as it is now.
    pub fn save_queue(&self) -> BoxFuture<'static, Result<()>> {
        let (session_id, queue) = {
            let state = self.state();
            (state.session_id.clone(), state.queue.serialize())
        };
        match session_id {
            Some(session_id) => self.persistence.queue(&session_id, queue),
            None => Box::pin(async { Ok(()) }),
        }
    }

    /// Ends when every event so far was told and written.
    pub fn flush(&self) -> BoxFuture<'static, Result<()>> {
        let told = self.step(|runtime| runtime.persistence.flush());
        Box::pin(async move { told.await?.await })
    }
}
