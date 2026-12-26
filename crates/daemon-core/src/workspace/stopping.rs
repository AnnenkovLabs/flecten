use std::sync::{Arc, MutexGuard};

use fl_base::{BoxFuture, task};
use fl_ports::OnDrop;
use tokio::sync::watch;

use super::Workspace;
use super::state::{State, Stopping};
use crate::runtime_process::RuntimeProcess;
use crate::schema::Retention;
use crate::timer::Timer;

/// How the runtime ends on purpose, and who keeps it from that.
impl Workspace {
    /// Asks the runtime to end. Begins at the call and goes on when nobody waits for it.
    pub(super) fn stop(&self, mut state: MutexGuard<'_, State>) -> BoxFuture<'static, ()> {
        let mut done = if let Some(stopping) = &state.stopping {
            stopping.done.clone()
        } else {
            state.restarts.cancel();
            let Some(slot) = &state.runtime else {
                return Box::pin(std::future::ready(()));
            };
            let process = slot.process.clone();
            let (finish, done) = watch::channel(false);
            // Set before the process hears of it: it may report its exit from inside `stop`.
            let (now, later) = match process {
                Some(process) => (Some((process, finish)), None),
                None => (None, Some(finish)),
            };
            state.stopping = Some(Stopping {
                done: done.clone(),
                finish: later,
            });
            drop(state);
            if let Some((process, finish)) = now {
                self.end(process, finish);
            }
            done
        };
        Box::pin(async move {
            let _ = done.wait_for(|over| *over).await;
        })
    }

    /// Stops the process and then tells `finish`.
    pub(super) fn end(&self, process: Arc<dyn RuntimeProcess>, finish: watch::Sender<bool>) {
        let _guard = self.runtime.enter();
        let stopped = process.stop();
        let this = self.this.clone();
        task::spawn(
            "runtime stop",
            Box::pin(async move {
                stopped.await;
                if let Some(this) = this.upgrade() {
                    this.stopped();
                }
                finish.send_replace(true);
            }),
        );
    }

    fn stopped(&self) {
        let mut state = self.lock();
        state.stopping = None;
        state.runtime = None;
        state.ready = false;
        state.fail_pending(true);
        let again = std::mem::take(&mut state.restart) || !state.outbox.is_empty();
        if again && !state.closed {
            self.start(state);
        } else {
            state.outbox.clear();
            state.fail_pending(false);
        }
    }

    /// Keeps the runtime while the handle lives, for work that no stream waits for.
    pub fn retain_task(&self) -> OnDrop {
        let mut state = self.lock();
        state.leases += 1;
        state.idle = None;
        let this = self.this.clone();
        OnDrop::new(Box::new(move || {
            if let Some(this) = this.upgrade() {
                this.release(false);
            }
        }))
    }

    /// Gives back one lease. `now` stops a `clients` runtime at once when it was the last one.
    pub(super) fn release(&self, now: bool) {
        let mut state = self.lock();
        state.leases -= 1;
        if state.leases > 0 || state.closed || self.options.retain != Retention::Clients {
            return;
        }
        if now {
            drop(self.stop(state));
        } else {
            self.arm_idle_stop(&mut state);
        }
    }

    pub(super) fn arm_idle_stop(&self, state: &mut State) {
        if self.options.retain != Retention::Clients {
            return;
        }
        let this = self.this.clone();
        let expired = Box::new(move || {
            if let Some(this) = this.upgrade()
                && this.lock().leases == 0
            {
                task::spawn("idle stop", Box::pin(this.stop_idle()));
            }
        });
        state.idle = Some(Timer::new(&self.runtime, self.options.grace, expired));
    }

    /// Nobody watching is no reason to cut off an agent at work: a busy runtime is asked again later.
    async fn stop_idle(self: Arc<Self>) {
        let idle = self.restartable().await.unwrap_or(true);
        let mut state = self.lock();
        if state.leases > 0 || state.closed {
            return;
        }
        if idle {
            drop(self.stop(state));
        } else {
            self.arm_idle_stop(&mut state);
        }
    }
}
