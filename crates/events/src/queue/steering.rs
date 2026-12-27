use std::collections::HashSet;

use super::item::{QueueItem, QueueItemMode, QueueItemState};

/// Messages that go into the running turn at its next boundary, each once.
#[derive(Debug, Default)]
pub struct SteeringController {
    pending: Vec<QueueItem>,
    seen: HashSet<String>,
}

impl SteeringController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes a new message, or the new state of one that waits here. Tells whether it is new.
    pub fn push(&mut self, item: &QueueItem) -> bool {
        if item.mode != QueueItemMode::Steer || self.seen.contains(&item.id) {
            return false;
        }
        let index = self.pending.iter().position(|entry| entry.id == item.id);
        match (index, item.state == QueueItemState::Pending) {
            (Some(index), true) => self.pending[index] = item.clone(),
            (Some(index), false) => {
                self.pending.remove(index);
            }
            (None, true) => {
                self.pending.push(item.clone());
                return true;
            }
            (None, false) => {}
        }
        false
    }

    /// Takes a message out without having delivered it, so it can be pushed again.
    pub fn withdraw(&mut self, id: &str) {
        self.pending.retain(|entry| entry.id != id);
    }

    /// Hands out everything that waits.
    pub fn take_at_boundary(&mut self) -> Vec<QueueItem> {
        let taken = std::mem::take(&mut self.pending);
        self.seen.extend(taken.iter().map(|item| item.id.clone()));
        taken
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.seen.clear();
    }
}
