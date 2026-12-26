use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use tokio::sync::oneshot;
use tokio::task::{JoinHandle, JoinSet};

use crate::{Abort, BoxFuture, Error, Result};

type PanicLog = Box<dyn Fn(&'static str, &str) + Send + Sync>;

static PANIC_LOG: OnceLock<PanicLog> = OnceLock::new();

/// Receives the task name and the message of every panic in a task. The first call wins; until
/// then panics go to stderr.
pub fn log_panics_to(log: PanicLog) {
    let _ = PANIC_LOG.set(log);
}

fn report(name: &'static str, panic: &(dyn Any + Send)) {
    let message = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown panic");
    match PANIC_LOG.get() {
        Some(log) => log(name, message),
        None => eprintln!("task {name} panicked: {message}"),
    }
}

/// Runs `work` on its own. Dropping the handle does not stop it; a panic is logged with `name`.
pub fn spawn(name: &'static str, work: BoxFuture<'static, ()>) -> JoinHandle<()> {
    tokio::spawn(logged(name, work))
}

async fn logged(name: &'static str, work: BoxFuture<'static, ()>) {
    if let Err(panic) = AssertUnwindSafe(work).catch_unwind().await {
        report(name, &*panic);
    }
}

/// Starts `work` now and gives its result. Dropping the result does not stop the work.
pub fn detached<T: Send + 'static>(
    name: &'static str,
    work: BoxFuture<'static, Result<T>>,
) -> BoxFuture<'static, Result<T>> {
    let (send, receive) = oneshot::channel();
    spawn(
        name,
        Box::pin(async move {
            let _ = send.send(work.await);
        }),
    );
    Box::pin(async move { receive.await.unwrap_or_else(|_| Err(lost(name))) })
}

/// `detached`, but the first step of `work` is done when this returns, so works begun one after the
/// other start in that order. The caller must hold no lock that `work` takes.
pub fn begun<T: Send + 'static>(
    name: &'static str,
    work: BoxFuture<'static, Result<T>>,
) -> BoxFuture<'static, Result<T>> {
    let (send, receive) = oneshot::channel();
    let work = async move {
        let _ = send.send(work.await);
    };
    let mut work: BoxFuture<'static, ()> = Box::pin(logged(name, Box::pin(work)));
    if (&mut work).now_or_never().is_none() {
        tokio::spawn(work);
    }
    Box::pin(async move { receive.await.unwrap_or_else(|_| Err(lost(name))) })
}

/// Starts blocking work, such as file access, on the thread pool for it. It always runs to its end.
pub fn blocking<T: Send + 'static>(
    name: &'static str,
    work: Box<dyn FnOnce() -> Result<T> + Send>,
) -> BoxFuture<'static, Result<T>> {
    let handle = tokio::task::spawn_blocking(move || {
        std::panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| {
            report(name, &*panic);
            Err(lost(name))
        })
    });
    Box::pin(async move { handle.await.unwrap_or_else(|_| Err(lost(name))) })
}

fn lost(name: &'static str) -> Error {
    Error::internal(format!("task {name} ended without a result"))
}

/// Owns background tasks, so none of them outlives its owner.
pub struct TaskScope {
    abort: Abort,
    /// Nothing once the scope is disposed.
    tasks: Mutex<Option<JoinSet<()>>>,
}

impl TaskScope {
    /// The scope also stops with `parent`.
    pub fn new(parent: &Abort) -> Self {
        Self {
            abort: parent.child(),
            tasks: Mutex::new(Some(JoinSet::new())),
        }
    }

    /// The signal that the tasks of this scope should follow.
    pub fn abort(&self) -> &Abort {
        &self.abort
    }

    /// Starts a task of this scope. A disposed scope drops the work instead.
    pub fn spawn(&self, name: &'static str, work: BoxFuture<'static, ()>) {
        if let Some(tasks) = self.lock().as_mut() {
            while tasks.try_join_next().is_some() {}
            tasks.spawn(logged(name, work));
        }
    }

    /// Stops the signal, gives the tasks `grace` to end by themselves, then drops and joins the rest.
    pub fn dispose(&self, grace: Duration) -> BoxFuture<'static, ()> {
        self.abort.cancel();
        let tasks = self.lock().take();
        Box::pin(async move {
            let Some(mut tasks) = tasks else { return };
            let all = async { while tasks.join_next().await.is_some() {} };
            let _ = tokio::time::timeout(grace, all).await;
            tasks.shutdown().await;
        })
    }

    fn lock(&self) -> MutexGuard<'_, Option<JoinSet<()>>> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for TaskScope {
    fn drop(&mut self) {
        self.abort.cancel();
    }
}
