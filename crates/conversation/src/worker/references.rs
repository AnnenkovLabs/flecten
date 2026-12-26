//! Ids under which the user sees the calls of the Worker. They never depend on the ids of a provider
//! or on the calls of another chat.

use std::collections::HashMap;

use fl_base::hash::uuid;
use fl_events::{Event, EventKind};
use indexmap::IndexMap;

const LATEST: usize = 1024;

/// The mapping between the ids of the provider and those that are shown.
#[derive(Debug, Default)]
pub(crate) struct References {
    /// Shown id by the id of the provider, which may use one again.
    latest: IndexMap<String, String>,
    /// Id of the provider by the shown id, for calls that run.
    active: HashMap<String, String>,
}

impl References {
    /// The id under which the Worker knows a running call.
    pub fn raw(&self, shown: &str) -> Option<&str> {
        self.active.get(shown).map(String::as_str)
    }

    /// The event with ids for the user.
    pub fn shown(&mut self, event: &Event) -> Event {
        let mut event = event.clone();
        match &mut event.kind {
            EventKind::MessageFinished(message) => {
                for call in &message.tool_calls {
                    self.set(&call.id, new_reference());
                }
                for call in &mut message.tool_calls {
                    call.id = self.reference(&call.id);
                }
            }
            EventKind::ToolStarted { call } => {
                let shown = self.reference(&call.id);
                let raw = std::mem::replace(&mut call.id, shown.clone());
                self.active.insert(shown, raw);
            }
            EventKind::ToolFinished { call, .. } => {
                call.id = self.reference(&call.id);
                self.active.remove(&call.id);
            }
            EventKind::ToolOutput { call_id, .. } => *call_id = self.reference(call_id),
            EventKind::SubagentStarted { subagent } => {
                subagent.call_id = self.reference(&subagent.call_id);
            }
            EventKind::ApprovalRequested { approval } => {
                if let Some(id) = approval.call_id.as_mut().filter(|id| !id.is_empty()) {
                    *id = self.reference(id);
                }
            }
            _ => {}
        }
        event
    }

    fn set(&mut self, raw: &str, shown: String) {
        self.latest.shift_remove(raw);
        self.latest.insert(raw.to_owned(), shown);
        let mut extra = self.latest.len().saturating_sub(LATEST);
        if extra > 0 {
            let active = &self.active;
            // A running call keeps its id until it ends.
            self.latest.retain(|key, shown| {
                let keep = extra == 0 || key == raw || active.contains_key(shown);
                extra -= usize::from(!keep);
                keep
            });
        }
    }

    fn reference(&mut self, raw: &str) -> String {
        if let Some(shown) = self.latest.get(raw) {
            return shown.clone();
        }
        let shown = new_reference();
        self.set(raw, shown.clone());
        shown
    }
}

fn new_reference() -> String {
    format!("w_{}", uuid())
}
