//! What the pool counts while something goes on.

use std::sync::Arc;

use fl_base::task;
use futures_util::FutureExt;

use super::Inner;
use super::hosted::Hosted;

const MAX_IDLE_HANDLES: usize = 8;

/// A command on its way to a session. A handle can look idle between its creation and the first
/// event, so it is not closed meanwhile.
pub(super) struct Flight {
    pool: Arc<Inner>,
    session: Option<String>,
}

impl Flight {
    pub(super) fn new(pool: &Arc<Inner>, session: Option<&str>) -> Self {
        if let Some(id) = session {
            *pool.lock().in_flight.entry(id.into()).or_default() += 1;
        }
        Self {
            pool: Arc::clone(pool),
            session: session.map(str::to_owned),
        }
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        if let Some(id) = &self.session {
            self.pool.lock().leave_flight(id);
        }
        self.pool.close_idle();
    }
}

/// A run from its command to its end.
pub(super) struct LiveRun(Arc<Inner>);

impl LiveRun {
    pub(super) fn new(pool: &Arc<Inner>) -> Self {
        pool.lock().live_runs += 1;
        Self(Arc::clone(pool))
    }
}

impl Drop for LiveRun {
    fn drop(&mut self) {
        self.0.lock().live_runs -= 1;
    }
}

/// Keeps commands out of a session while its history changes.
pub(super) struct Editing {
    pub(super) pool: Arc<Inner>,
    pub(super) session: String,
    /// Terminals of the closed handle wait for a new one, so there has to be one.
    pub(super) reopens: bool,
}

impl Drop for Editing {
    fn drop(&mut self) {
        self.pool.lock().editing.remove(&self.session);
        if self.reopens {
            let (pool, session) = (Arc::clone(&self.pool), self.session.clone());
            let open = async move { drop(pool.open(&session).await) };
            task::spawn("session with terminals", Box::pin(open));
        }
    }
}

/// The place of a run that has not begun yet.
pub(super) struct Reserved {
    pub(super) pool: Arc<Inner>,
    pub(super) id: u64,
}

impl Drop for Reserved {
    fn drop(&mut self) {
        self.pool.lock().slots.retain(|slot| slot.id != self.id);
    }
}

impl Inner {
    /// Closes the idle handles beyond the limit that were not used for the longest time.
    fn close_idle(self: &Arc<Self>) {
        let may_close = {
            let sessions = self.lock();
            if sessions.by_id.len() <= MAX_IDLE_HANDLES {
                return;
            }
            let mut open: Vec<(String, Arc<Hosted>)> = Vec::new();
            for (id, hosted) in &sessions.by_id {
                if sessions.may_close(id, hosted) {
                    open.push((id.clone(), Arc::clone(hosted)));
                }
            }
            open
        };
        let mut idle: Vec<_> = may_close
            .into_iter()
            .filter(|(_, hosted)| hosted.is_idle())
            .collect();
        idle.sort_by_key(|(_, hosted)| hosted.used());
        idle.truncate(idle.len().saturating_sub(MAX_IDLE_HANDLES));
        for (id, hosted) in idle {
            let mut sessions = self.lock();
            if !sessions.may_close(&id, &hosted) || sessions.remove(&id).is_none() {
                continue;
            }
            drop(sessions);
            self.summaries.clear(&id);
            self.stream.forget(&id);
            let factory = Arc::clone(&self.factory);
            task::spawn(
                "idle session end",
                Box::pin(async move {
                    // What else belongs to the session is freed even when its handle fails to end.
                    let ended = std::panic::AssertUnwindSafe(hosted.handle.dispose());
                    let _ = ended.catch_unwind().await;
                    factory.on_evict(id).await;
                }),
            );
        }
    }
}
