use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_ports::Subscription;

/// Listeners in the order they came. A subscription holds no listener after it is dropped.
pub(super) struct Listeners<L>(Arc<Mutex<Entries<L>>>);

struct Entries<L> {
    next: u64,
    list: Vec<(u64, L)>,
}

impl<L: Send + 'static> Listeners<L> {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Entries {
            next: 0,
            list: Vec::new(),
        })))
    }

    pub fn add(&self, listener: L) -> Subscription {
        let mut entries = lock(&self.0);
        let id = entries.next;
        entries.next += 1;
        entries.list.push((id, listener));
        drop(entries);
        let entries = Arc::downgrade(&self.0);
        Subscription::new(Box::new(move || {
            let removed = entries.upgrade().and_then(|entries| {
                let mut entries = lock(&entries);
                let at = entries.list.iter().position(|(entry, _)| *entry == id)?;
                Some(entries.list.remove(at))
            });
            // What a listener holds may itself end a subscription, so it goes without the lock.
            drop(removed);
        }))
    }

    /// Removes all of them.
    pub fn take(&self) -> Vec<L> {
        let list = std::mem::take(&mut lock(&self.0).list);
        list.into_iter().map(|(_, listener)| listener).collect()
    }
}

impl<L: Clone> Listeners<L> {
    /// Copies, so that a listener may subscribe or leave while it is told.
    pub fn all(&self) -> Vec<L> {
        let entries = lock(&self.0);
        entries.list.iter().map(|(_, one)| one.clone()).collect()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::Listeners;

    #[test]
    fn a_dropped_subscription_ends_only_its_own_listener() {
        let listeners = Listeners::new();
        let first = listeners.add(1);
        let _second = listeners.add(2);
        drop(first);
        listeners.add(3).forget();
        assert_eq!(listeners.all(), [2, 3]);
        assert_eq!(listeners.take(), [2, 3]);
        assert!(listeners.all().is_empty());
    }
}
