//! Which conversation a session holds, and with which options.

use std::sync::Arc;

use fl_agent_context::ChatHistory;
use fl_base::Result;
use fl_base::hash::new_id;
use fl_ports::SessionUpdate;

use crate::runtime::{Runtime, lock};

impl Runtime {
    /// A run, its start or a compaction between runs is in progress.
    pub fn busy(&self) -> bool {
        let state = self.state();
        state.active.is_some() || state.starting || self.compaction.running()
    }

    /// The session of the run, or the one of the next run.
    pub fn owner(&self) -> Option<String> {
        let state = self.state();
        let active = state.active.as_ref().map(|run| run.session_id.clone());
        active.or_else(|| state.session_id.clone())
    }

    pub fn reserve_session_id(&self) -> String {
        let mut state = self.state();
        state.session_id.get_or_insert_with(|| new_id("s")).clone()
    }

    /// The conversation of the session, from disk when nobody asked for it yet.
    pub async fn load_history(&self) -> Result<ChatHistory> {
        let session_id = self.state().session_id.clone();
        match session_id {
            Some(session_id) => self.adopt_history(&session_id).await,
            None => Ok(self.state().history.clone()),
        }
    }

    /// Makes the conversation of `session_id` the one of this session.
    pub async fn adopt_history(&self, session_id: &str) -> Result<ChatHistory> {
        {
            let state = self.state();
            if state.history_of.as_deref() == Some(session_id) {
                return Ok(state.history.clone());
            }
        }
        let load = self.options().load_history.clone();
        let messages = match load {
            Some(load) => load(session_id.to_owned()).await?,
            None => Vec::new(),
        };
        let mut state = self.state();
        // A run may have taken it over while this read was on its way.
        if state.history_of.as_deref() != Some(session_id) {
            state.history = ChatHistory::new(messages);
            state.history_of = Some(session_id.to_owned());
        }
        Ok(state.history.clone())
    }

    /// Changes the options now, or after the run that uses them.
    pub fn update(&self, change: SessionUpdate) {
        {
            let mut state = self.state();
            if state.active.is_some() || state.starting {
                return state.deferred.push(change);
            }
        }
        self.apply(vec![change]);
    }

    pub fn apply(&self, changes: Vec<SessionUpdate>) {
        if changes.is_empty() {
            return;
        }
        let before = self.options();
        let mut next = (*before).clone();
        for change in changes {
            change(&mut next);
        }
        if next.system != before.system {
            self.state().history.reset_prefix();
        }
        if let Some(settings) = &next.terminal {
            self.terminals.configure(settings.clone());
        }
        self.persistence
            .write_to(next.on_event.clone(), next.save_queue.clone());
        *lock(&self.options) = Arc::new(next);
    }
}
