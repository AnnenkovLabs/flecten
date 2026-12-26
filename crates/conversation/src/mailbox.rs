//! One task that changes the state of an owner, one step at a time.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use fl_base::{BoxFuture, Error, Result, task};
use tokio::sync::{mpsc, oneshot};

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The way from callbacks of a session to its chat, which is made after it.
pub(crate) struct Door<T>(Arc<OnceLock<Weak<T>>>);

impl<T> Clone for Door<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Door<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}

impl<T> Door<T> {
    pub fn open(&self, chat: &Arc<T>) {
        let _ = self.0.set(Arc::downgrade(chat));
    }

    /// `None` before the chat is made and after its end.
    pub fn chat(&self) -> Option<Arc<T>> {
        self.0.get()?.upgrade()
    }
}

type Step<T> = Box<dyn FnOnce(&Arc<T>) + Send>;

/// A step with its owner, who lives until his last step is done.
type Letter<T> = (Arc<T>, Step<T>);

pub(crate) struct Mailbox<T> {
    owner: Weak<T>,
    letters: mpsc::UnboundedSender<Letter<T>>,
}

impl<T: Send + Sync + 'static> Mailbox<T> {
    pub fn new(owner: Weak<T>) -> Self {
        let (letters, incoming) = mpsc::unbounded_channel();
        task::spawn("chat", Box::pin(work(incoming)));
        Self { owner, letters }
    }

    /// Does something after everything before it. Nothing happens once the owner is gone.
    pub fn post(&self, step: impl FnOnce(&Arc<T>) + Send + 'static) {
        if let Some(owner) = self.owner.upgrade() {
            let _ = self.letters.send((owner, Box::new(step)));
        }
    }

    /// The same, with an answer.
    pub fn step<R: Send + 'static>(
        &self,
        step: impl FnOnce(&Arc<T>) -> R + Send + 'static,
    ) -> BoxFuture<'static, Result<R>> {
        let (done, answer) = oneshot::channel();
        self.post(move |owner| {
            let _ = done.send(step(owner));
        });
        Box::pin(async move { answer.await.map_err(|_| Error::internal("The chat ended.")) })
    }
}

async fn work<T>(mut letters: mpsc::UnboundedReceiver<Letter<T>>) {
    while let Some((owner, step)) = letters.recv().await {
        // A listener that panics must not leave the chat without its task.
        let _ = catch_unwind(AssertUnwindSafe(|| step(&owner)));
    }
}
