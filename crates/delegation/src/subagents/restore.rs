//! Brings the subagents of a reopened chat back from its journal.

use std::collections::HashSet;

use fl_events::{Event, EventKind};
use fl_proto::subagents::{SubagentUpdate, dialogue};

use super::letters::PARENT;
use super::state::State;
use super::team::failed;

impl State {
    /// Reads the journal of the chat. A subagent without an end was interrupted.
    pub fn restore(&mut self, events: &[Event], session_id: &str) {
        let mut seen = HashSet::new();
        for event in events {
            match &event.kind {
                EventKind::SubagentStarted { subagent } => {
                    self.create(subagent.clone(), session_id);
                }
                EventKind::SubagentFinished {
                    id,
                    result,
                    cancelled,
                } => {
                    let Some(life) = self.tasks.get(id).map(|task| task.life.clone()) else {
                        continue;
                    };
                    self.end(id, &life, (**result).clone());
                    if *cancelled {
                        life.abort.cancel();
                    }
                }
                EventKind::SubagentEvent { id, event } => {
                    if let EventKind::SubagentUpdate { update } = &event.kind {
                        self.replay(id, update, &mut seen);
                    }
                }
                _ => {}
            }
        }
        let open: Vec<_> = self
            .tasks
            .iter()
            .filter(|(_, task)| task.life.result.get().is_none())
            .map(|(id, task)| (id.clone(), task.life.clone()))
            .collect();
        for (id, life) in open {
            life.abort.cancel();
            self.end(&id, &life, failed("Interrupted child session."));
        }
        self.prune();
    }

    fn replay(&mut self, id: &str, update: &SubagentUpdate, seen: &mut HashSet<String>) {
        let Some(task) = self.tasks.get_mut(id) else {
            return;
        };
        match update {
            SubagentUpdate::Delete => self.forget(id),
            SubagentUpdate::Peers { allowed } => task.letters.peers = *allowed,
            SubagentUpdate::Pause { .. } => {}
            SubagentUpdate::Message { message } => {
                task.letters.record((**message).clone(), false);
                let for_parent =
                    dialogue(message).is_none_or(|pair| pair.iter().any(|side| side.id == PARENT));
                if for_parent && seen.insert(message.id.clone()) {
                    self.parent.record((**message).clone(), false);
                }
            }
        }
    }
}
