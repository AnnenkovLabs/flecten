use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

/// What waits for one reader. The producers never wait for it: a reader that falls too far behind is
/// cut off, reconnects and continues from its cursor.
pub(crate) struct Outbox<T> {
    queue: Mutex<Queue<T>>,
    changed: Notify,
    /// The most that may wait, in the weights that `push` gets.
    limit: usize,
}

struct Queue<T> {
    items: VecDeque<(T, usize)>,
    /// Of `items` and of the one on its way.
    weight: usize,
    on_its_way: Option<usize>,
    /// The newest of the values that replace each other, for when nothing else waits.
    level: Option<T>,
    ended: bool,
    cut: bool,
}

impl<T: Send> Outbox<T> {
    pub fn new(limit: usize) -> Self {
        let queue = Queue {
            items: VecDeque::new(),
            weight: 0,
            on_its_way: None,
            level: None,
            ended: false,
            cut: false,
        };
        Self {
            queue: Mutex::new(queue),
            changed: Notify::new(),
            limit,
        }
    }

    /// Queues what a stream begins with. It is bounded by the replay ring and does not count towards
    /// the limit: a client that is far behind has to get all of it to catch up.
    pub fn open(&self, items: Vec<T>) {
        let mut queue = self.lock();
        if !queue.ended {
            queue.items.extend(items.into_iter().map(|item| (item, 0)));
        }
        drop(queue);
        self.changed.notify_waiters();
    }

    pub fn push(&self, item: T, weight: usize) {
        let mut queue = self.lock();
        if queue.ended {
            return;
        }
        queue.weight += weight;
        if queue.weight > self.limit {
            queue.items.clear();
            queue.level = None;
            queue.ended = true;
            queue.cut = true;
        } else {
            queue.items.push_back((item, weight));
        }
        drop(queue);
        self.changed.notify_waiters();
    }

    /// Queues a value that makes the previous one worthless: only the newest waits for a slow reader.
    pub fn level(&self, item: T) {
        let mut queue = self.lock();
        if !queue.ended {
            queue.level = Some(item);
        }
        drop(queue);
        self.changed.notify_waiters();
    }

    /// Takes nothing more. What waits still goes out, and `last` after it.
    pub fn end(&self, last: Option<T>) {
        let mut queue = self.lock();
        if !queue.ended {
            queue.ended = true;
            queue.level = None;
            queue.items.extend(last.map(|item| (item, 0)));
        }
        drop(queue);
        self.changed.notify_waiters();
    }

    pub fn is_ended(&self) -> bool {
        self.lock().ended
    }

    /// The next thing to send, or nothing after the last one. Asking for it says that the one before
    /// is on the wire.
    pub async fn next(&self) -> Option<T> {
        loop {
            let changed = self.changed.notified();
            {
                let mut queue = self.lock();
                queue.weight -= queue.on_its_way.take().unwrap_or(0);
                if let Some((item, weight)) = queue.items.pop_front() {
                    queue.on_its_way = Some(weight);
                    return Some(item);
                }
                if let Some(level) = queue.level.take() {
                    return Some(level);
                }
                if queue.ended {
                    return None;
                }
            }
            changed.await;
        }
    }

    /// Resolves once nothing more is taken.
    pub async fn ended(&self) {
        self.until(|queue| queue.ended).await;
    }

    /// Resolves once the reader fell too far behind.
    pub async fn cut(&self) {
        self.until(|queue| queue.cut).await;
    }

    async fn until(&self, over: fn(&Queue<T>) -> bool) {
        loop {
            let changed = self.changed.notified();
            if over(&self.lock()) {
                return;
            }
            changed.await;
        }
    }

    fn lock(&self) -> MutexGuard<'_, Queue<T>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::Outbox;

    #[test]
    fn only_the_newest_level_waits_for_a_slow_reader_and_nothing_else_is_lost() {
        let outbox = Outbox::new(100);
        outbox.push("one", 1);
        outbox.level("half");
        outbox.level("full");
        outbox.push("two", 1);
        let next = || outbox.next().now_or_never();
        assert_eq!(next(), Some(Some("one")));
        assert_eq!(next(), Some(Some("two")));
        assert_eq!(next(), Some(Some("full")));
        assert_eq!(next(), None);
        outbox.level("again");
        assert_eq!(next(), Some(Some("again")));
        outbox.end(Some("bye"));
        outbox.push("late", 1);
        assert_eq!(next(), Some(Some("bye")));
        assert_eq!(next(), Some(None));
        outbox.open(vec!["missed"]);
        assert_eq!(next(), Some(None));
        assert_eq!(outbox.cut().now_or_never(), None);
    }

    #[test]
    fn a_reader_that_is_too_far_behind_is_cut_off_but_a_long_replay_is_not() {
        let outbox = Outbox::new(3);
        outbox.open(vec![0; 10]);
        outbox.push(1, 2);
        assert!(!outbox.is_ended());
        for _ in 0..11 {
            assert!(outbox.next().now_or_never().flatten().is_some());
        }
        // What is on its way still counts.
        outbox.push(2, 2);
        assert!(outbox.cut().now_or_never().is_some());
        assert_eq!(outbox.next().now_or_never(), Some(None));
    }
}
