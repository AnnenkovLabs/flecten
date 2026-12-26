//! How long a call may go without progress. Time spent waiting for the person does not count.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::{ApprovalOutcome, ApprovalPrompt};
use fl_proto::image_generation::ImageProgress;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::{ApprovalGate, PermissionEngine, ToolContext, ToolProgress};

const CEILING: Duration = Duration::from_secs(600);

struct State {
    /// Since when `remaining` runs down.
    started: Instant,
    remaining: Duration,
    paused: u32,
}

/// The time one call has left.
pub struct Deadline {
    budget: Duration,
    created: Instant,
    state: Mutex<State>,
    changed: Notify,
}

impl Deadline {
    /// A deadline that runs from now on.
    pub fn new(budget: Duration) -> Arc<Self> {
        let now = Instant::now();
        Arc::new(Self {
            budget,
            created: now,
            state: Mutex::new(State {
                started: now,
                remaining: budget,
                paused: 0,
            }),
            changed: Notify::new(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends when the time is used up.
    pub fn expired(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.run_down())
    }

    async fn run_down(&self) {
        loop {
            // Made before the look at the state, so that no change in between is missed.
            let changed = self.changed.notified();
            let end = {
                let state = self.state();
                (state.paused == 0).then(|| state.started + state.remaining)
            };
            match end {
                None => changed.await,
                Some(end) if Instant::now() >= end => return,
                Some(end) => tokio::select! {
                    () = tokio::time::sleep_until(end) => {}
                    () = changed => {}
                },
            }
        }
    }

    fn pause(self: &Arc<Self>) -> Pause {
        {
            let mut state = self.state();
            if state.paused == 0 {
                state.remaining = state.remaining.saturating_sub(state.started.elapsed());
            }
            state.paused += 1;
        }
        self.changed.notify_waiters();
        Pause(Arc::clone(self))
    }

    /// Progress gives the whole budget again, up to five budgets and ten minutes in all.
    fn progressed(&self) {
        let ceiling = self.budget.max(CEILING.min(self.budget.saturating_mul(5)));
        {
            let mut state = self.state();
            if state.paused > 0 {
                return;
            }
            state.started = Instant::now();
            state.remaining = self
                .budget
                .min(ceiling.saturating_sub(self.created.elapsed()));
        }
        self.changed.notify_waiters();
    }

    /// The context of the call with `signal`, whose approvals stop the clock and whose progress
    /// winds it up again.
    pub fn scope(self: &Arc<Self>, mut context: ToolContext, signal: Abort) -> ToolContext {
        context.signal = signal;
        context.progress = Some(Arc::new(Progress {
            inner: context.progress.take(),
            deadline: Arc::clone(self),
        }));
        self.pausing(context)
    }

    /// The context with approvals that stop the clock.
    pub fn pausing(self: &Arc<Self>, mut context: ToolContext) -> ToolContext {
        context.approvals = context.approvals.take().map(|inner| {
            let deadline = Arc::clone(self);
            Arc::new(Gate { inner, deadline }) as Arc<dyn ApprovalGate>
        });
        context
    }
}

struct Pause(Arc<Deadline>);

impl Drop for Pause {
    fn drop(&mut self) {
        {
            let mut state = self.0.state();
            state.paused -= 1;
            if state.paused == 0 {
                state.started = Instant::now();
            }
        }
        self.0.changed.notify_waiters();
    }
}

struct Progress {
    inner: Option<Arc<dyn ToolProgress>>,
    deadline: Arc<Deadline>,
}

impl ToolProgress for Progress {
    fn output(&self, text: &str) {
        self.deadline.progressed();
        if let Some(inner) = &self.inner {
            inner.output(text);
        }
    }

    fn image(&self, image: ImageProgress) {
        self.deadline.progressed();
        if let Some(inner) = &self.inner {
            inner.image(image);
        }
    }

    fn alive(&self) {
        self.deadline.progressed();
        if let Some(inner) = &self.inner {
            inner.alive();
        }
    }
}

struct Gate {
    inner: Arc<dyn ApprovalGate>,
    deadline: Arc<Deadline>,
}

impl ApprovalGate for Gate {
    fn wait(
        &self,
        prompt: ApprovalPrompt,
        signal: Abort,
        authority: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>> {
        let deadline = Arc::clone(&self.deadline);
        let waiting = self.inner.wait(prompt, signal, authority);
        Box::pin(async move {
            let _pause = deadline.pause();
            waiting.await
        })
    }
}
