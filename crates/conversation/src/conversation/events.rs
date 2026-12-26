//! Events of the two sessions on their way into the chat.

use std::sync::Arc;

use fl_base::task;
use fl_events::{Event, EventKind};
use fl_proto::actor::is_human;

use super::core::Core;
use crate::worker::rollback::checkpoint_of;

impl Core {
    pub fn note_worker(self: &Arc<Self>, event: &Event) {
        let shown = {
            let mut state = self.state();
            match &event.kind {
                EventKind::SessionStarted(_) => state.run.last_turn = None,
                EventKind::TurnFinished { reason, .. } => {
                    state.run.last_turn = Some(reason.clone());
                }
                _ => {}
            }
            state.recovery.note(&event.kind);
            let shown = state.references.shown(event);
            state.acceptance.note_tool(event, &shown);
            Box::new(shown)
        };
        let kind = EventKind::WorkerEvent { event: shown };
        let told = self.emit(Event::new(&self.parent_id, kind));
        let EventKind::WorkerEvent { event } = &told.kind else {
            return;
        };
        let is_news = {
            let mut state = self.state();
            if state.muted || state.disposed {
                if let EventKind::SessionFinished { result } = &event.kind {
                    state.run.result = Some((**result).clone());
                }
                return;
            }
            if let Some(id) = checkpoint_of(&event.kind) {
                state.checkpoint = Some(id.to_owned());
            }
            state.notices.observe(&event.kind)
        };
        self.watchdog.observe(&event.kind);
        if is_news {
            self.schedule();
        }
    }

    pub fn note_talker(self: &Arc<Self>, event: Event) {
        {
            let mut state = self.state();
            match &event.kind {
                EventKind::SessionStarted(started) => state.acceptance.note_start(started),
                EventKind::SteerApplied(applied) if is_human(applied.actor) => {
                    state.acceptance.note_words(&applied.text);
                }
                _ => {}
            }
            state.relay.note(&event.kind);
        }
        let told = self.emit(event);
        if !matches!(told.kind, EventKind::SessionFinished { .. }) {
            return;
        }
        self.state().notices.note_talker();
        // The end of a run is told before the session takes the next message or compacts.
        let core = self.clone();
        let work = async move {
            let _ = core.talker.flush().await;
            core.talker.settled().await;
            core.mail.post(|core| {
                core.settle_halt();
                core.schedule();
            });
        };
        task::spawn("talker end", Box::pin(work));
    }
}
