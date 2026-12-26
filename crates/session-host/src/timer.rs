//! Something to do later, unless it is dropped before.

use std::time::Duration;

use fl_base::task;
use tokio::task::JoinHandle;

/// Dropping it stops the wait.
pub(crate) struct Timer(JoinHandle<()>);

impl Timer {
    pub(crate) fn after(
        name: &'static str,
        delay: Duration,
        work: Box<dyn FnOnce() + Send>,
    ) -> Self {
        Self(task::spawn(
            name,
            Box::pin(async move {
                tokio::time::sleep(delay).await;
                work();
            }),
        ))
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.0.abort();
    }
}
