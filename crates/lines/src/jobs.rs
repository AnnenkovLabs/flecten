//! Work that goes on beside a call, so that the end can wait for it.

use fl_base::{BoxFuture, task};
use tokio::sync::watch;

/// Counts what is still going on.
pub(crate) struct Jobs(watch::Sender<usize>);

/// Counts as work until it is dropped.
pub(crate) struct Running(watch::Sender<usize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

impl Jobs {
    pub fn new() -> Self {
        Self(watch::Sender::new(0))
    }

    pub fn running(&self) -> Running {
        self.0.send_modify(|count| *count += 1);
        Running(self.0.clone())
    }

    pub fn start(&self, name: &'static str, work: BoxFuture<'static, ()>) {
        let running = self.running();
        task::spawn(
            name,
            Box::pin(async move {
                let _running = running;
                work.await;
            }),
        );
    }

    /// Resolves once nothing goes on.
    pub async fn settled(&self) {
        let _ = self.0.subscribe().wait_for(|count| *count == 0).await;
    }
}
