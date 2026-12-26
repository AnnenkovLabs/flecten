//! One thread that writes the diagnostics files in order.

use std::sync::{Arc, Mutex, PoisonError, mpsc};

use fl_base::{Error, Result};
use tokio::sync::oneshot;

type Job = Box<dyn FnOnce() -> Result<()> + Send>;

enum Message {
    Write(Job),
    Flush(oneshot::Sender<()>),
}

/// Writes in the order they were asked for; the last failure is kept for the bundle.
pub(crate) struct Writer {
    sender: mpsc::Sender<Message>,
    failure: Arc<Mutex<Option<String>>>,
}

impl Writer {
    pub(crate) fn new() -> Self {
        let (sender, receiver) = mpsc::channel::<Message>();
        let failure = Arc::new(Mutex::new(None));
        let failed = failure.clone();
        let spawned = std::thread::Builder::new()
            .name("diagnostics".to_owned())
            .spawn(move || {
                for message in receiver {
                    match message {
                        Message::Write(job) => {
                            if let Err(error) = job() {
                                *failed.lock().unwrap_or_else(PoisonError::into_inner) =
                                    Some(error.message);
                            }
                        }
                        Message::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        if let Err(error) = spawned {
            *failure.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(Error::from(error).message);
        }
        Self { sender, failure }
    }

    pub(crate) fn enqueue(&self, job: Job) {
        // The thread is gone only when it could not start, and that failure is already kept.
        let _ = self.sender.send(Message::Write(job));
    }

    pub(crate) async fn flush(&self) {
        let (done, wait) = oneshot::channel();
        if self.sender.send(Message::Flush(done)).is_ok() {
            let _ = wait.await;
        }
    }

    pub(crate) fn failure(&self) -> Option<String> {
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}
