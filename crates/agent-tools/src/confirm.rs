//! The first call of a destructive tool only shows what it would do; the same call again does it,
//! and the approval in between names it, because `risk` is synchronous and cannot look it up.
//! Without that approval step nothing is ever done.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

pub(crate) struct Confirmations<P>(Mutex<HashMap<String, (P, bool)>>);

impl<P: Clone> Confirmations<P> {
    pub(crate) fn new() -> Self {
        Self(Mutex::new(HashMap::new()))
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, (P, bool)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn offer(&self, key: String, plan: P) {
        self.entries().insert(key, (plan, false));
    }

    /// For `risk`: the plan this approval is about to name.
    pub(crate) fn name(&self, key: &str) -> Option<P> {
        self.entries().get_mut(key).map(|entry| {
            entry.1 = true;
            entry.0.clone()
        })
    }

    /// For `execute`: the named plan, once.
    pub(crate) fn take(&self, key: &str) -> Option<P> {
        self.take_if(key, |_| true)
    }

    /// `take` of a plan that `own` accepts, so one chat cannot run what another was shown.
    pub(crate) fn take_if(&self, key: &str, own: impl FnOnce(&P) -> bool) -> Option<P> {
        let mut entries = self.entries();
        let (plan, named) = entries.get(key)?;
        if !*named || !own(plan) {
            return None;
        }
        entries.remove(key).map(|entry| entry.0)
    }
}

#[cfg(test)]
mod tests {
    use super::Confirmations;

    #[test]
    fn only_a_named_plan_is_taken_once() {
        let waiting = Confirmations::new();
        waiting.offer("a".into(), 1);
        assert_eq!(waiting.take("a"), None);
        assert_eq!(waiting.name("a"), Some(1));
        assert_eq!(waiting.take("a"), Some(1));
        assert_eq!(waiting.take("a"), None);
        assert_eq!(waiting.name("a"), None);
    }
}
