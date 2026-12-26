//! Which states of a session are worth a line in its journal.

use fl_events::{Event, EventKind};
use fl_proto::session_state::{SessionPhase, SessionState};
use indexmap::IndexMap;

const MAX_SNAPSHOTS: usize = 128;

/// The last state written for each session, its Worker and its subagents.
#[derive(Default)]
pub(super) struct Snapshots(IndexMap<(String, String), SessionState>);

impl Snapshots {
    /// Whether the event has to be written. A state that differs only in counters does not.
    pub(super) fn is_news(&mut self, event: &Event) -> bool {
        let (scope, state) = match &event.kind {
            EventKind::SessionState { state } => (String::new(), state),
            EventKind::WorkerEvent { event } => match &event.kind {
                EventKind::SessionState { state } => ("worker".into(), state),
                _ => return true,
            },
            EventKind::SubagentEvent { id, event } => match &event.kind {
                EventKind::SessionState { state } => (format!("subagent:{id}"), state),
                _ => return true,
            },
            _ => return true,
        };
        if state.phase == SessionPhase::Writing && state.stop_requested != Some(true) {
            return false;
        }
        let mut state = SessionState::clone(state);
        state.epoch.clear();
        state.revision = 0;
        state.turns = 0;
        state.planning = None;
        for job in &mut state.jobs {
            job.duration_ms = 0.0;
        }
        let key = (event.session_id.clone(), scope);
        if self.0.get(&key) == Some(&state) {
            return false;
        }
        self.0.shift_remove(&key);
        self.0.insert(key, state);
        if self.0.len() > MAX_SNAPSHOTS {
            self.0.shift_remove_index(0);
        }
        true
    }

    /// The next state of the session is written again.
    pub(super) fn forget(&mut self, session_id: &str) {
        self.0.retain(|(session, _), _| session != session_id);
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}
