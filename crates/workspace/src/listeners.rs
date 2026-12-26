//! Who hears the Git events of the project.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_ports::{OnDrop, Subscription};
use fl_proto_services::git::GitEvent;

pub(crate) type GitListener = Arc<dyn Fn(&GitEvent) + Send + Sync>;

#[derive(Default)]
struct State {
    next: u64,
    list: Vec<(u64, GitListener)>,
}

#[derive(Clone, Default)]
pub(crate) struct Listeners(Arc<Mutex<State>>);

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Listeners {
    pub fn add(&self, listener: GitListener) -> Subscription {
        let mut state = lock(&self.0);
        let id = state.next;
        state.next += 1;
        state.list.push((id, listener));
        let shared = self.0.clone();
        OnDrop::new(Box::new(move || {
            lock(&shared).list.retain(|(other, _)| *other != id);
        }))
    }

    pub fn emit(&self, event: &GitEvent) {
        let list: Vec<GitListener> = lock(&self.0).list.iter().map(|(_, l)| l.clone()).collect();
        for listener in list {
            listener(event);
        }
    }

    pub fn clear(&self) {
        lock(&self.0).list.clear();
    }
}
