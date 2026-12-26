use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};

use futures_util::FutureExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::{Abort, BoxFuture, Error, Result, abortable, task};

/// Runs work one at a time, in the order of the calls. A failure does not affect the next work.
#[derive(Clone)]
pub struct Serializer(Arc<Semaphore>);

/// The right to be the only one at work; dropping it lets the next one in.
pub struct Turn(#[allow(dead_code)] OwnedSemaphorePermit);

impl Default for Serializer {
    fn default() -> Self {
        Self::new()
    }
}

impl Serializer {
    pub fn new() -> Self {
        Self(Arc::new(Semaphore::new(1)))
    }

    /// Takes a place in the queue now and resolves when its turn comes.
    pub fn turn(&self, abort: &Abort) -> BoxFuture<'static, Result<Turn>> {
        abortable(self.queue(), abort)
    }

    /// Runs `work` when its turn comes, on its own: a stopped signal ends only the waiting, and the
    /// next work still waits for this one. Work whose signal stops before its turn never starts.
    pub fn run<T: Send + 'static>(
        &self,
        name: &'static str,
        work: BoxFuture<'static, Result<T>>,
        abort: &Abort,
    ) -> BoxFuture<'static, Result<T>> {
        let turn = self.queue();
        let signal = abort.clone();
        let queued = async move {
            let _turn = turn.await?;
            signal.check()?;
            work.await
        };
        abortable(task::detached(name, Box::pin(queued)), abort)
    }

    /// Resolves when the work queued so far has ended.
    pub fn settled(&self) -> BoxFuture<'static, ()> {
        let turn = self.queue();
        Box::pin(async move {
            let _ = turn.await;
        })
    }

    fn queue(&self) -> BoxFuture<'static, Result<Turn>> {
        // The first poll puts the request into the fair queue of the semaphore, so the order is
        // that of the calls and not of whoever is awaited first.
        let mut permit = tokio::task::unconstrained(Arc::clone(&self.0).acquire_owned()).boxed();
        match permit.poll_unpin(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(permit) => Box::pin(std::future::ready(Self::turned(permit))),
            Poll::Pending => Box::pin(async move { Self::turned(permit.await) }),
        }
    }

    fn turned(permit: Result<OwnedSemaphorePermit, tokio::sync::AcquireError>) -> Result<Turn> {
        permit
            .map(Turn)
            .map_err(|_| Error::internal("the queue is closed"))
    }

    fn is_idle(&self) -> bool {
        Arc::strong_count(&self.0) == 1 && self.0.available_permits() == 1
    }
}

/// One `Serializer` per key. Keys that nobody uses are forgotten.
#[derive(Default)]
pub struct KeyedSerializer(Mutex<HashMap<String, Serializer>>);

impl KeyedSerializer {
    pub fn new() -> Self {
        Self::default()
    }

    /// See `Serializer::turn`. A turn must not ask for another turn of the same key.
    pub fn turn(&self, key: &str, abort: &Abort) -> BoxFuture<'static, Result<Turn>> {
        self.with(key, |queue| queue.turn(abort))
    }

    /// See `Serializer::run`. Work must not queue more work under its own key and wait for it.
    pub fn run<T: Send + 'static>(
        &self,
        key: &str,
        name: &'static str,
        work: BoxFuture<'static, Result<T>>,
        abort: &Abort,
    ) -> BoxFuture<'static, Result<T>> {
        self.with(key, |queue| queue.run(name, work, abort))
    }

    /// Resolves when the work queued so far under `key` has ended.
    pub fn settled(&self, key: &str) -> BoxFuture<'static, ()> {
        self.with(key, Serializer::settled)
    }

    /// The request is queued while the map is locked, so an idle queue cannot be forgotten under it.
    fn with<R>(&self, key: &str, queue: impl FnOnce(&Serializer) -> R) -> R {
        let mut queues = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !queues.contains_key(key) {
            queues.retain(|_, queue| !queue.is_idle());
        }
        queue(queues.entry(key.to_owned()).or_default())
    }
}
