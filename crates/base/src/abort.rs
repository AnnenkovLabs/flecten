use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::{BoxFuture, Error, Result, task};

/// Why work was stopped. It is an error, so stopped work fails with it. Callers tell their own
/// reasons apart by code: `const BUDGET: Code = Code::new("budget")`, then
/// `abort.reason().is_some_and(|reason| reason.code == BUDGET)`.
pub type AbortReason = Error;

/// A cancellation signal and its switch: clones are the same signal, children follow their parent.
#[derive(Clone)]
pub struct Abort(Arc<Node>);

struct Node {
    /// Fires with this signal and with its first parent.
    token: CancellationToken,
    /// The other signals that stop this one.
    others: Vec<CancellationToken>,
    /// The earliest deadline of this signal and its parents.
    deadline: Option<Instant>,
    own: OnceLock<(Instant, AbortReason)>,
    timeout: Option<(Instant, AbortReason)>,
    parents: Vec<Abort>,
}

impl Default for Abort {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Abort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Abort")
            .field("reason", &self.reason())
            .finish()
    }
}

impl Abort {
    pub fn new() -> Self {
        Self(Arc::new(Node {
            token: CancellationToken::new(),
            others: Vec::new(),
            deadline: None,
            own: OnceLock::new(),
            timeout: None,
            parents: Vec::new(),
        }))
    }

    /// A signal that stops with this one and can be stopped alone.
    pub fn child(&self) -> Self {
        Self::join(std::slice::from_ref(self), None)
    }

    /// A signal that stops as soon as one of `sources` does, with the reason of that one.
    pub fn any(sources: &[Abort]) -> Self {
        Self::join(sources, None)
    }

    /// A child that also stops after `after`.
    pub fn with_timeout(&self, after: Duration) -> Self {
        self.with_timeout_reason(after, Error::timeout(after))
    }

    pub fn with_timeout_reason(&self, after: Duration, reason: AbortReason) -> Self {
        let timeout = Instant::now().checked_add(after).map(|at| (at, reason));
        Self::join(std::slice::from_ref(self), timeout)
    }

    /// A signal of its own that stops after `after`.
    pub fn timeout(after: Duration) -> Self {
        Self::new().with_timeout(after)
    }

    fn join(parents: &[Abort], timeout: Option<(Instant, AbortReason)>) -> Self {
        let mut others = Vec::new();
        for (index, parent) in parents.iter().enumerate() {
            if index > 0 {
                others.push(parent.0.token.clone());
            }
            others.extend(parent.0.others.iter().cloned());
        }
        let deadlines = parents.iter().filter_map(|parent| parent.0.deadline);
        Self(Arc::new(Node {
            token: parents
                .first()
                .map(|p| p.0.token.child_token())
                .unwrap_or_default(),
            others,
            deadline: deadlines.chain(timeout.iter().map(|(at, _)| *at)).min(),
            own: OnceLock::new(),
            timeout,
            parents: parents.to_vec(),
        }))
    }

    /// Stops this signal and its children. Only the first reason counts.
    pub fn abort(&self, reason: AbortReason) {
        if self.0.own.set((Instant::now(), reason)).is_ok() {
            self.0.token.cancel();
        }
    }

    /// Stops with the plain reason `cancelled`.
    pub fn cancel(&self) {
        self.abort(Error::cancelled());
    }

    pub fn is_aborted(&self) -> bool {
        self.0.token.is_cancelled()
            || self.0.others.iter().any(CancellationToken::is_cancelled)
            || self.0.deadline.is_some_and(|at| at <= Instant::now())
    }

    /// The first reason that stopped this signal, or nothing while it runs.
    pub fn reason(&self) -> Option<AbortReason> {
        if !self.is_aborted() {
            return None;
        }
        Some(
            self.first()
                .map_or_else(Error::cancelled, |(_, reason)| reason),
        )
    }

    fn first(&self) -> Option<(Instant, AbortReason)> {
        let now = Instant::now();
        let own = self.0.own.get().cloned();
        let timeout = self.0.timeout.clone().filter(|(at, _)| *at <= now);
        let parents = self.0.parents.iter().filter_map(Abort::first);
        own.into_iter()
            .chain(timeout)
            .chain(parents)
            .min_by_key(|(at, _)| *at)
    }

    /// Fails with the reason once the signal has stopped.
    pub fn check(&self) -> Result<()> {
        self.reason().map_or(Ok(()), Err)
    }

    /// Resolves with the reason when the signal stops.
    pub fn cancelled(&self) -> BoxFuture<'static, AbortReason> {
        let signal = self.clone();
        Box::pin(async move {
            let node = &signal.0;
            let mut tokens: FuturesUnordered<_> = std::iter::once(&node.token)
                .chain(&node.others)
                .map(CancellationToken::cancelled)
                .collect();
            match node.deadline {
                Some(at) => tokio::select! {
                    _ = tokens.next() => {}
                    () = tokio::time::sleep_until(at) => {}
                },
                None => {
                    tokens.next().await;
                }
            }
            signal.reason().unwrap_or_else(Error::cancelled)
        })
    }

    /// Waits for `duration`, or fails with the reason if the signal stops first.
    pub fn sleep(&self, duration: Duration) -> BoxFuture<'static, Result<()>> {
        let sleep = async move {
            tokio::time::sleep(duration).await;
            Ok(())
        };
        abortable(Box::pin(sleep), self)
    }
}

/// Runs `work` until it ends or the signal stops. Then the work is dropped, which stops it too.
pub fn abortable<'a, T: Send + 'a>(
    work: BoxFuture<'a, Result<T>>,
    abort: &Abort,
) -> BoxFuture<'a, Result<T>> {
    let abort = abort.clone();
    Box::pin(async move {
        abort.check()?;
        tokio::select! {
            biased;
            result = work => result,
            reason = abort.cancelled() => Err(reason),
        }
    })
}

/// Stops only the waiting: the work goes on to its end, so it can finish a write or keep its lock.
/// Work whose signal had already stopped is not started.
pub fn abortable_detached<T: Send + 'static>(
    name: &'static str,
    work: BoxFuture<'static, Result<T>>,
    abort: &Abort,
) -> BoxFuture<'static, Result<T>> {
    match abort.check() {
        Ok(()) => abortable(task::detached(name, work), abort),
        Err(reason) => Box::pin(std::future::ready(Err(reason))),
    }
}
