use std::time::{Duration, Instant};

use fl_ports::TerminalLimits;
use tokio::task::JoinHandle;

use super::{resource_limit_violation, usage};

/// Windows answers through a new PowerShell each time.
const MIN_INTERVAL: Duration = if cfg!(windows) {
    Duration::from_secs(1)
} else {
    Duration::ZERO
};

/// Looks at the processes of a command until it is dropped, and tells each time a limit is broken.
pub struct ResourceMonitor(JoinHandle<()>);

impl ResourceMonitor {
    /// `root` and `isolated` are those of `kill_process_tree`.
    pub fn start(
        root: u32,
        isolated: bool,
        limits: TerminalLimits,
        interval: Duration,
        on_violation: Box<dyn Fn(String) + Send + Sync>,
    ) -> Self {
        let interval = interval.max(MIN_INTERVAL);
        Self(fl_base::task::spawn(
            "resource monitor",
            Box::pin(async move {
                let mut pause = interval;
                loop {
                    tokio::time::sleep(pause).await;
                    let started = Instant::now();
                    let violation = match usage::read(root, isolated).await {
                        Ok(usage) => resource_limit_violation(&usage, &limits),
                        Err(error) => Some(format!("Resource monitoring failed: {error}")),
                    };
                    if let Some(message) = violation {
                        on_violation(message);
                    }
                    // With thousands of processes in the system the looks stay a tenth of the time.
                    pause = interval.max(started.elapsed() * 9);
                }
            }),
        ))
    }
}

impl Drop for ResourceMonitor {
    fn drop(&mut self) {
        self.0.abort();
    }
}
