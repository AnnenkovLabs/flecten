//! The subagents of a chat behind one lock, so a message, an end and a wait never pass each other.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_events::EventKind;
use fl_events::subagent::SubagentRunResult;
use fl_ports::{EventSink, SubagentState, SubagentTask};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep_until};

use super::state::{Life, State};

pub(super) struct Team {
    state: Mutex<State>,
    changed: Notify,
    emit: EventSink,
}

impl Team {
    pub fn new(emit: EventSink) -> Self {
        Self {
            state: Mutex::new(State::new()),
            changed: Notify::new(),
            emit,
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the team, wakes who waits for a change and sends the new events.
    pub fn update<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let result = change(&mut self.lock());
        self.changed.notify_waiters();
        self.send();
        result
    }

    /// Sends one event after those that wait already.
    pub fn publish(&self, event: EventKind) {
        self.lock().outbox.push_back(event);
        self.send();
    }

    /// Sends events in order and without the lock, because a listener may ask the team something.
    fn send(&self) {
        let mut state = self.lock();
        if state.sending {
            return;
        }
        state.sending = true;
        while let Some(event) = state.outbox.pop_front() {
            drop(state);
            (self.emit)(event);
            state = self.lock();
        }
        state.sending = false;
    }

    /// Looks at the team after every change until `look` finds something. `None` when time is over.
    async fn until<T>(
        &self,
        deadline: Option<Instant>,
        mut look: impl FnMut(&State) -> Option<T> + Send,
    ) -> Option<T> {
        loop {
            // Registered before the look, so no change between the two is missed.
            let changed = self.changed.notified();
            let found = look(&self.lock());
            if found.is_some() {
                return found;
            }
            match deadline {
                None => changed.await,
                Some(at) => tokio::select! {
                    () = changed => {}
                    () = sleep_until(at) => return None,
                },
            }
        }
    }

    /// Waits until the mailbox of `id` has something to look at, or the time is over.
    pub async fn wait_for_mail(&self, id: &str, signal: &Abort, timeout: Duration) -> Result<()> {
        signal.check()?;
        let mut seen = None;
        let news = self.until(Instant::now().checked_add(timeout), |state| {
            let Some(letters) = state.letters(id) else {
                return Some(());
            };
            let before = *seen.get_or_insert(letters.wakes);
            let news = letters.pending() || letters.closed || letters.paused;
            (news || letters.wakes != before).then_some(())
        });
        tokio::select! {
            _ = news => Ok(()),
            reason = signal.cancelled() => Err(reason),
        }
    }

    /// Waits while the owner of a mailbox is paused.
    pub async fn while_paused(&self, id: &str, signal: &Abort) -> Result<()> {
        let go = self.until(None, |state| {
            let paused = state.letters(id).is_some_and(|letters| letters.paused);
            (!paused).then_some(())
        });
        tokio::select! {
            _ = go => signal.check(),
            reason = signal.cancelled() => Err(reason),
        }
    }

    /// Waits for the end of a subagent, its pause or a message for the parent.
    pub async fn wait_for_task(
        &self,
        id: &str,
        timeout: Duration,
        signal: &Abort,
    ) -> Result<SubagentTask> {
        let (mut task, life) = self.task(id)?;
        let id = task.info.id.clone();
        let news = self.until(Instant::now().checked_add(timeout), |state| {
            let over = state
                .tasks
                .get(&id)
                .is_none_or(|entry| entry.life.result.get().is_some() || entry.letters.paused);
            (over || state.parent.pending()).then_some(())
        });
        tokio::select! {
            _ = news => {}
            _ = signal.cancelled() => {}
        }
        let mut state = self.lock();
        if let Some(entry) = state.tasks.get(&id) {
            task = entry.snapshot();
        } else {
            // Forgotten meanwhile; the result is still known.
            task.result = life.result.get().cloned();
            task.state = match &task.result {
                _ if life.abort.is_aborted() => SubagentState::Stopped,
                Some(result) if result.ok => SubagentState::Succeeded,
                _ => SubagentState::Failed,
            };
        }
        if task.result.is_some() {
            state.parent.updates.shift_remove(&id);
        }
        Ok(task)
    }

    /// Waits for the end of a subagent, whatever else happens.
    pub async fn ended(&self, life: &Life) -> SubagentRunResult {
        let ended = self.until(None, |_| life.result.get().cloned());
        ended
            .await
            .unwrap_or_else(|| failed("The subagent ended without a result."))
    }

    /// A subagent by id or name.
    pub fn task(&self, id: &str) -> Result<(SubagentTask, Arc<Life>)> {
        let state = self.lock();
        let entry = state.find(id).and_then(|id| state.tasks.get(&id));
        entry
            .map(|entry| (entry.snapshot(), entry.life.clone()))
            .ok_or_else(|| Error::invalid("Unknown subagent. Use operation=list."))
    }
}

/// A result of a subagent that never answered.
pub(super) fn failed(error: impl Into<String>) -> SubagentRunResult {
    SubagentRunResult {
        ok: false,
        summary: String::new(),
        data: None,
        error: Some(error.into()),
        usage: Default::default(),
    }
}
