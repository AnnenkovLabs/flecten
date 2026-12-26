//! What the chats cost, for the status of the window.

use indexmap::IndexSet;
use std::collections::HashMap;

use fl_events::{Event, EventKind};
use fl_proto::actor::Actor;
use fl_proto_services::twin::TwinPhase;
use fl_proto_services::twin_activity::{TwinActivity, TwinActivityState};

use crate::lru;

const MAX_TRACKED_SESSIONS: usize = 128;
const WORKER: &str = ":worker";

/// The cost of a chat; absent when a part of it is unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spend {
    pub cost: Option<f64>,
}

#[derive(Clone, Copy)]
struct Sum {
    cost: f64,
    known: bool,
}

const ZERO: Sum = Sum {
    cost: 0.0,
    known: true,
};

/// The budget already prices worker and translation on their own; status reuses that total.
#[derive(Default)]
pub struct RunSpend {
    values: HashMap<String, Spend>,
    twin: HashMap<String, Sum>,
    worker_carry: HashMap<String, Sum>,
    tasks: HashMap<String, String>,
    order: IndexSet<String>,
}

impl RunSpend {
    fn touch(&mut self, id: &str) {
        let base = id.strip_suffix(WORKER).unwrap_or(id);
        for old in lru::touch(&mut self.order, base.to_owned(), MAX_TRACKED_SESSIONS) {
            self.delete(&old);
        }
    }

    pub fn note(&mut self, event: &Event) {
        let Some(id) = event.session() else { return };
        self.note_as(id, event);
    }

    fn note_as(&mut self, id: &str, event: &Event) {
        if id.is_empty() {
            return;
        }
        self.touch(id);
        match &event.kind {
            EventKind::TwinActivity { activity } => self.note_twin(id, activity),
            EventKind::WorkerEvent { event: inner } => {
                let worker = format!("{id}{WORKER}");
                if matches!(inner.kind, EventKind::SessionStarted(_)) && self.twin.contains_key(id)
                {
                    let mut carry = self.worker_carry.get(id).copied().unwrap_or(ZERO);
                    if let Some(prior) = self.values.get(&worker) {
                        carry.cost += prior.cost.unwrap_or(0.0);
                        carry.known &= prior.cost.is_some();
                    }
                    self.worker_carry.insert(id.to_owned(), carry);
                }
                self.note_as(&worker, inner);
            }
            EventKind::SessionStarted(started) => {
                let human = !id.ends_with(WORKER)
                    && started.internal != Some(true)
                    && started.resumed != Some(true)
                    && started.continuation != Some(true)
                    && started.role != Some(fl_events::event::RunRole::Worker)
                    && started.actor != Some(Actor::Twin);
                if human {
                    self.twin.remove(id);
                    self.worker_carry.remove(id);
                    self.values.remove(&format!("{id}{WORKER}"));
                    self.tasks.remove(id);
                }
                self.values.insert(id.to_owned(), Spend::default());
            }
            EventKind::Budget { budget } => {
                if let Some(value) = self.values.get_mut(id) {
                    value.cost = budget.spent.cost_usd;
                }
            }
            _ => {}
        }
    }

    fn note_twin(&mut self, id: &str, activity: &TwinActivity) {
        if activity.state == TwinActivityState::Disabled {
            self.twin.remove(id);
            self.worker_carry.remove(id);
            self.tasks.remove(id);
            return;
        }
        if matches!(
            activity.phase,
            TwinPhase::Prepare | TwinPhase::Checkpoint | TwinPhase::Final
        ) && activity.state == TwinActivityState::Running
        {
            let task = activity.task_id.as_deref().filter(|task| !task.is_empty());
            if let Some(task) = task
                && self.tasks.get(id).map(String::as_str) != Some(task)
            {
                self.twin.insert(id.to_owned(), ZERO);
                self.worker_carry.insert(id.to_owned(), ZERO);
                self.values.remove(&format!("{id}{WORKER}"));
                self.tasks.insert(id.to_owned(), task.to_owned());
            } else if !self.twin.contains_key(id) {
                self.twin.insert(id.to_owned(), ZERO);
                self.worker_carry.insert(id.to_owned(), ZERO);
            }
        }
        let task = activity.task_id.as_deref().filter(|task| !task.is_empty());
        let current = task.is_none_or(|task| self.tasks.get(id).map(String::as_str) == Some(task));
        if let Some(usage) = &activity.usage
            && current
        {
            let value = self.twin.entry(id.to_owned()).or_insert(ZERO);
            value.cost += usage.cost_usd.unwrap_or(0.0);
            value.known &= usage.cost_usd.is_some();
        }
    }

    pub fn get(&self, id: &str) -> Option<Spend> {
        let talker = self.values.get(id).copied();
        let worker = self.values.get(&format!("{id}{WORKER}"));
        let twin = self.twin.get(id);
        if worker.is_none() && twin.is_none() {
            return talker;
        }
        let carry = self.worker_carry.get(id);
        let known = worker.is_none_or(|w| w.cost.is_some())
            && twin.is_none_or(|t| t.known)
            && carry.is_none_or(|c| c.known);
        let cost = talker
            .and_then(|talker| talker.cost)
            .filter(|_| known)
            .map(|cost| {
                cost + worker.and_then(|w| w.cost).unwrap_or(0.0)
                    + twin.map_or(0.0, |t| t.cost)
                    + carry.map_or(0.0, |c| c.cost)
            });
        Some(Spend { cost })
    }

    pub fn delete(&mut self, id: &str) {
        self.order.shift_remove(id);
        self.values.remove(id);
        self.values.remove(&format!("{id}{WORKER}"));
        self.twin.remove(id);
        self.worker_carry.remove(id);
        self.tasks.remove(id);
    }
}
