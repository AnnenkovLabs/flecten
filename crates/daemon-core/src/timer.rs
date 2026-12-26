use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::task::AbortHandle;

/// Runs one short job after a delay, unless it is dropped before.
pub struct Timer {
    task: AbortHandle,
    fired: Arc<AtomicBool>,
}

impl Timer {
    /// Starts counting on `runtime`; the caller may be on any thread.
    pub fn new(runtime: &Handle, delay: Duration, job: Box<dyn FnOnce() + Send>) -> Self {
        let fired = Arc::new(AtomicBool::new(false));
        let started = Arc::clone(&fired);
        let task = runtime.spawn(async move {
            tokio::time::sleep(delay).await;
            started.store(true, Ordering::Relaxed);
            job();
        });
        Self {
            task: task.abort_handle(),
            fired,
        }
    }

    /// Whether the job has begun.
    pub fn is_over(&self) -> bool {
        self.fired.load(Ordering::Relaxed)
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
