//! Connection attempts of one server: one at a time, repeated on a timer while that can help.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result, abortable, task};
use fl_proto::mcp::McpServerState as State;
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::Instant;

const BASE_DELAY: Duration = Duration::from_millis(250);
const MAX_DELAY: Duration = Duration::from_secs(5);
/// Failures after which the next attempts are rare.
const QUICK_ATTEMPTS: u32 = 5;
/// Finds a server again after the network or the service was away for a while.
const SLOW_DELAY: Duration = Duration::from_secs(60);
/// A connection that ended sooner counts as one more failed attempt, so a server that crashes
/// right after it started is not restarted over and over.
const STABLE: Duration = Duration::from_secs(60);

/// The health of a connection at one moment.
#[derive(Debug, Clone)]
pub(crate) struct HealthSnapshot {
    pub state: State,
    pub next_retry_at: Option<i64>,
    /// The error that ended the last attempt or the connection.
    pub failure: Option<Error>,
}

type ShouldRetry = Box<dyn Fn(&Error, bool) -> bool + Send + Sync>;

pub(crate) struct HealthOptions {
    pub connect: Box<dyn Fn(Abort) -> BoxFuture<'static, Result<()>> + Send + Sync>,
    pub on_change: Box<dyn Fn(HealthSnapshot) + Send + Sync>,
    /// `(error, connected before)`. False leaves the server `failed` until someone reconnects it.
    pub should_retry: ShouldRetry,
}

#[derive(Clone)]
pub(crate) struct McpHealth(Arc<Inner>);

struct Inner {
    options: HealthOptions,
    status: Mutex<Status>,
}

struct Status {
    now: HealthSnapshot,
    consecutive_failures: u32,
    connected_before: bool,
    /// When the connection that works now was opened.
    ready_since: Option<Instant>,
    timer: Option<AbortHandle>,
    /// The running attempt: its signal, and a channel that closes when it ends.
    running: Option<(Abort, watch::Receiver<()>)>,
    /// The connection broke before the attempt that opened it was over.
    lost: Option<Error>,
}

impl McpHealth {
    pub fn new(options: HealthOptions) -> Self {
        let now = HealthSnapshot {
            state: State::Connecting,
            next_retry_at: None,
            failure: None,
        };
        let status = Status {
            now,
            consecutive_failures: 0,
            connected_before: false,
            ready_since: None,
            timer: None,
            running: None,
            lost: None,
        };
        Self(Arc::new(Inner {
            options,
            status: Mutex::new(status),
        }))
    }

    pub fn is_closed(&self) -> bool {
        self.0.lock().now.state == State::Closed
    }

    /// Connects now, or joins the attempt that is running. The attempt starts at once and goes on
    /// when the future is dropped; its outcome goes to `on_change`.
    pub fn reconnect(&self) -> BoxFuture<'static, Result<()>> {
        if self.is_closed() {
            return Box::pin(async { Err(Error::invalid("MCP health is closed")) });
        }
        let attempt = Inner::attempt(&self.0, true);
        Box::pin(async move {
            attempt.await;
            Ok(())
        })
    }

    /// The connection broke.
    pub fn mark_degraded(&self, error: Error) {
        let mut status = self.0.lock();
        if status.now.state == State::Closed {
            return;
        }
        if status.running.is_some() {
            status.lost = Some(error);
            return;
        }
        let snapshot = Inner::fail(&self.0, &mut status, error);
        drop(status);
        (self.0.options.on_change)(snapshot);
    }

    pub fn close(&self) {
        let mut status = self.0.lock();
        if status.now.state == State::Closed {
            return;
        }
        status.now.state = State::Closed;
        status.now.next_retry_at = None;
        status.stop_timer();
        if let Some((abort, _)) = status.running.take() {
            abort.cancel();
        }
        let snapshot = status.now.clone();
        drop(status);
        (self.0.options.on_change)(snapshot);
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts an attempt or joins the running one; `fresh` forgets the failures before it.
    fn attempt(self: &Arc<Self>, fresh: bool) -> BoxFuture<'static, ()> {
        let mut status = self.lock();
        if status.now.state == State::Closed {
            return Box::pin(async {});
        }
        let mut wait = match &status.running {
            Some((_, wait)) => wait.clone(),
            None => {
                let (done, wait) = watch::channel(());
                let abort = Abort::new();
                status.stop_timer();
                status.running = Some((abort.clone(), wait.clone()));
                status.lost = None;
                if fresh {
                    status.consecutive_failures = 0;
                }
                let now = &mut status.now;
                now.state = State::Connecting;
                now.next_retry_at = None;
                let snapshot = now.clone();
                drop(status);
                (self.options.on_change)(snapshot);
                let inner = self.clone();
                task::spawn(
                    "mcp-connect",
                    Box::pin(async move {
                        let result =
                            abortable((inner.options.connect)(abort.clone()), &abort).await;
                        inner.finish(result);
                        drop(done);
                    }),
                );
                wait
            }
        };
        Box::pin(async move { while wait.changed().await.is_ok() {} })
    }

    fn finish(self: &Arc<Self>, result: Result<()>) {
        let mut status = self.lock();
        if status.now.state == State::Closed {
            return;
        }
        status.running = None;
        let lost = status.lost.take();
        let snapshot = match result.and_then(|()| lost.map_or(Ok(()), Err)) {
            Ok(()) => {
                status.ready_since = Some(Instant::now());
                status.connected_before = true;
                status.now.failure = None;
                status.now.state = State::Ready;
                status.now.clone()
            }
            Err(error) => Self::fail(self, &mut status, error),
        };
        drop(status);
        (self.options.on_change)(snapshot);
    }

    fn fail(inner: &Arc<Self>, status: &mut Status, error: Error) -> HealthSnapshot {
        let lasted = status.ready_since.take().map(|since| since.elapsed());
        if lasted.is_some_and(|lasted| lasted >= STABLE) {
            status.consecutive_failures = 0;
        }
        status.consecutive_failures += 1;
        status.stop_timer();
        status.now.next_retry_at = None;
        let retries = (inner.options.should_retry)(&error, status.connected_before);
        status.now.failure = Some(error);
        status.now.state = if retries {
            State::Degraded
        } else {
            State::Failed
        };
        if retries {
            let delay = if status.consecutive_failures < QUICK_ATTEMPTS {
                MAX_DELAY.min(BASE_DELAY * 2u32.pow(status.consecutive_failures - 1))
            } else {
                SLOW_DELAY
            };
            status.now.next_retry_at = Some(now_ms() + delay.as_millis() as i64);
            let weak = Arc::downgrade(inner);
            let timer = tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                let Some(inner) = weak.upgrade() else { return };
                // From here on the timer is over, so the attempt must not stop this task.
                inner.lock().timer = None;
                drop(inner.attempt(false));
            });
            status.timer = Some(timer.abort_handle());
        }
        status.now.clone()
    }
}

impl Status {
    fn stop_timer(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A health whose attempts end with `outcomes`, and the states it went through.
    fn health(
        outcomes: impl Fn(usize) -> Result<()> + Send + Sync + 'static,
        retries: bool,
    ) -> (McpHealth, Arc<Mutex<Vec<State>>>) {
        let states = Arc::new(Mutex::new(Vec::new()));
        let (seen, attempts) = (states.clone(), Mutex::new(0));
        let health = McpHealth::new(HealthOptions {
            connect: Box::new(move |_| {
                *attempts.lock().unwrap() += 1;
                let outcome = outcomes(*attempts.lock().unwrap());
                Box::pin(async move {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    outcome
                })
            }),
            on_change: Box::new(move |snapshot| seen.lock().unwrap().push(snapshot.state)),
            should_retry: Box::new(move |_, _| retries),
        });
        (health, states)
    }

    fn broken() -> Error {
        Error::invalid("broken")
    }

    #[tokio::test(start_paused = true)]
    async fn tries_again_until_it_works() {
        let outcome = |attempt| if attempt < 3 { Err(broken()) } else { Ok(()) };
        let (health, states) = health(outcome, true);
        health.reconnect().await.unwrap();
        tokio::time::sleep(Duration::from_secs(60)).await;
        use State::{Closed, Connecting, Degraded, Ready};
        let expected = [
            Connecting, Degraded, Connecting, Degraded, Connecting, Ready,
        ];
        assert_eq!(*states.lock().unwrap(), expected);
        health.close();
        assert_eq!(states.lock().unwrap().last(), Some(&Closed));
        assert!(health.reconnect().await.is_err());
    }

    fn attempts(states: &Mutex<Vec<State>>) -> usize {
        let states = states.lock().unwrap();
        let starts = states.iter().filter(|state| **state == State::Connecting);
        starts.count()
    }

    async fn pass(seconds: u64) {
        tokio::time::sleep(Duration::from_secs(seconds)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn slows_down_after_five_attempts_and_starts_anew_when_asked() {
        let (health, states) = health(|_| Err(broken()), true);
        health.reconnect().await.unwrap();
        pass(30).await;
        assert_eq!(attempts(&states), 5);
        pass(60).await;
        assert_eq!(attempts(&states), 6);
        health.reconnect().await.unwrap();
        pass(30).await;
        assert_eq!(attempts(&states), 11);
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_that_ends_at_once_counts_as_a_failure() {
        let (health, states) = health(|_| Ok(()), true);
        health.reconnect().await.unwrap();
        for _ in 0..4 {
            health.mark_degraded(broken());
            pass(10).await;
        }
        assert_eq!(attempts(&states), 5);
        health.mark_degraded(broken());
        pass(30).await;
        assert_eq!(attempts(&states), 5);
        // The slow attempt connects, and this connection lasts.
        pass(100).await;
        health.mark_degraded(broken());
        pass(1).await;
        assert_eq!(attempts(&states), 7);
    }

    #[tokio::test(start_paused = true)]
    async fn an_error_that_only_the_person_can_fix_is_final() {
        let (health, states) = health(|_| Err(broken()), false);
        health.reconnect().await.unwrap();
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert_eq!(*states.lock().unwrap(), [State::Connecting, State::Failed]);
    }

    #[tokio::test(start_paused = true)]
    async fn attempts_are_joined_and_a_loss_during_one_counts() {
        let (health, states) = health(|_| Ok(()), true);
        let (first, second) = (health.reconnect(), health.reconnect());
        health.mark_degraded(broken());
        first.await.unwrap();
        second.await.unwrap();
        use State::{Connecting, Degraded};
        assert_eq!(*states.lock().unwrap(), [Connecting, Degraded]);
    }
}
