//! What a chat knows about its subagents.

use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

use fl_base::markdown::markdown_value;
use fl_base::{Abort, Error, codes};
use fl_events::subagent::SubagentRunResult;
use fl_events::{Event, EventKind};
use fl_ports::{SubagentState, SubagentTask};
use fl_proto::subagents::{SubagentInfo, SubagentUpdate};
use indexmap::IndexMap;

use super::letters::{Letters, PARENT};
use super::tasks::MAX_COMPLETED_SUBAGENTS;

/// The part of a subagent that outlives its place in the list, for whoever waits for its end.
#[derive(Default)]
pub(super) struct Life {
    pub abort: Abort,
    pub result: OnceLock<SubagentRunResult>,
}

pub(super) struct Entry {
    pub info: SubagentInfo,
    pub session_id: String,
    pub life: Arc<Life>,
    pub letters: Letters,
}

impl Entry {
    pub fn state(&self) -> SubagentState {
        if self.life.abort.is_aborted() {
            return SubagentState::Stopped;
        }
        match self.life.result.get() {
            Some(result) if result.ok => SubagentState::Succeeded,
            Some(_) => SubagentState::Failed,
            None if self.letters.closed => SubagentState::Finishing,
            None if self.letters.paused => SubagentState::Paused,
            None => SubagentState::Running,
        }
    }

    pub fn snapshot(&self) -> SubagentTask {
        SubagentTask {
            info: self.info.clone(),
            state: self.state(),
            allow_peers: self.letters.peers,
            result: self.life.result.get().cloned(),
        }
    }
}

pub(super) struct State {
    pub tasks: IndexMap<String, Entry>,
    pub parent: Letters,
    /// Subagents that ended, the first one first.
    ended: Vec<String>,
    /// Number of subagents ever started; it gives the next one its name.
    pub started: usize,
    /// Events that still have to be sent, in order.
    pub outbox: VecDeque<EventKind>,
    /// Somebody is sending them.
    pub sending: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            tasks: IndexMap::new(),
            parent: Letters::new(PARENT),
            ended: Vec::new(),
            started: 0,
            outbox: VecDeque::new(),
            sending: false,
        }
    }

    pub fn create(&mut self, info: SubagentInfo, session_id: &str) -> Arc<Life> {
        let life = Arc::new(Life::default());
        let entry = Entry {
            session_id: session_id.to_owned(),
            life: life.clone(),
            letters: Letters::new(&info.id),
            info,
        };
        self.started += 1;
        self.tasks.insert(entry.info.id.clone(), entry);
        life
    }

    /// Id of a subagent by its id or name.
    pub fn find(&self, id: &str) -> Option<String> {
        let entry = self.tasks.get(id);
        entry
            .or_else(|| self.tasks.values().find(|task| task.info.name == id))
            .map(|task| task.info.id.clone())
    }

    /// The mailbox of a side; the parent has one too.
    pub fn letters(&self, id: &str) -> Option<&Letters> {
        if id == PARENT {
            Some(&self.parent)
        } else {
            self.tasks.get(id).map(|task| &task.letters)
        }
    }

    pub fn letters_mut(&mut self, id: &str) -> Option<&mut Letters> {
        if id == PARENT {
            Some(&mut self.parent)
        } else {
            self.tasks.get_mut(id).map(|task| &mut task.letters)
        }
    }

    /// Records what happened to a subagent in the journal of the chat.
    pub fn publish(&mut self, id: &str, update: SubagentUpdate) {
        let Some(task) = self.tasks.get(id) else {
            return;
        };
        let event = Event::new(&task.session_id, EventKind::SubagentUpdate { update });
        self.outbox.push_back(EventKind::SubagentEvent {
            id: id.to_owned(),
            event: Box::new(event),
        });
    }

    /// Tells the parent how a subagent stands now.
    pub fn announce(&mut self, id: &str) {
        let Some(task) = self.tasks.get(id) else {
            return;
        };
        let line = format!(
            "- {} ({}, {}): {}",
            markdown_value(&task.info.name),
            markdown_value(&task.info.agent),
            markdown_value(id),
            task.state().as_str(),
        );
        self.parent.updates.insert(id.to_owned(), line);
    }

    /// Keeps the result of a subagent and closes its mailbox.
    pub fn end(&mut self, id: &str, life: &Life, result: SubagentRunResult) {
        if life.result.set(result).is_ok()
            && let Some(task) = self.tasks.get_mut(id)
        {
            task.letters.closed = true;
            task.letters.wake();
            self.ended.push(id.to_owned());
        }
    }

    /// Ends a subagent whose run is over and tells the parent.
    pub fn finish(&mut self, id: &str, life: &Life, result: SubagentRunResult) {
        self.end(id, life, result.clone());
        self.outbox.push_back(EventKind::SubagentFinished {
            id: id.to_owned(),
            result: Box::new(result),
            cancelled: life.abort.is_aborted(),
        });
        self.announce(id);
        self.parent.wake();
        self.prune();
    }

    /// Stops a subagent. False when it is over or stops already.
    pub fn stop(&mut self, id: &str) -> bool {
        let Some(task) = self.find(id).and_then(|id| self.tasks.get_mut(&id)) else {
            return false;
        };
        if task.life.result.get().is_some() || task.life.abort.is_aborted() {
            return false;
        }
        task.letters.closed = true;
        task.letters.wake();
        task.life
            .abort
            .abort(Error::new(codes::CANCELLED, "Subagent stopped explicitly"));
        true
    }

    /// Pauses a subagent or changes its rights. False when it takes no more messages.
    pub fn control(&mut self, id: &str, update: SubagentUpdate) -> bool {
        let Some(id) = self.find(id) else {
            return false;
        };
        let Some(letters) = self.letters_mut(&id).filter(|letters| !letters.closed) else {
            return false;
        };
        match update {
            SubagentUpdate::Pause { paused } => {
                letters.paused = paused;
                letters.wake();
                self.parent.wake();
            }
            SubagentUpdate::Peers { allowed } => {
                letters.peers = allowed;
                let word = if allowed { "enabled" } else { "disabled" };
                letters
                    .updates
                    .insert("peers".to_owned(), format!("Peer messaging: {word}"));
                if !allowed {
                    letters.discard_pending(None);
                    for other in self.tasks.values_mut() {
                        other.letters.discard_pending(Some(&id));
                    }
                }
            }
            SubagentUpdate::Message { .. } | SubagentUpdate::Delete => return false,
        }
        self.publish(&id, update);
        true
    }

    pub fn forget(&mut self, id: &str) {
        self.tasks.shift_remove(id);
        self.ended.retain(|other| other != id);
        self.parent.remove(id);
        self.parent.updates.shift_remove(id);
    }

    /// Forgets the subagents that ended first. One whose end the parent has not heard of stays.
    pub fn prune(&mut self) {
        let extra = self.ended.len().saturating_sub(MAX_COMPLETED_SUBAGENTS);
        let heard = |id: &&String| !self.parent.updates.contains_key(*id);
        let old: Vec<String> = self
            .ended
            .iter()
            .filter(heard)
            .take(extra)
            .cloned()
            .collect();
        for id in old {
            self.forget(&id);
        }
    }
}
