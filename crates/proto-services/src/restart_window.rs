//! The retry budget of a child process.

use std::time::{Duration, Instant};

pub const RESTART_DELAYS_MS: [u64; 5] = [1_000, 2_000, 4_000, 8_000, 15_000];
const STABLE: Duration = Duration::from_secs(30);

/// Delays between restarts. A process that says hello and crashes at once does not refill them.
#[derive(Debug, Clone, Default)]
pub struct RestartWindow {
    failures: usize,
    ready_at: Option<Instant>,
}

impl RestartWindow {
    /// The process answered.
    pub fn ready(&mut self) {
        self.ready_at_time(Instant::now());
    }

    /// The wait before the next start, or none when the budget is spent.
    pub fn next_delay(&mut self) -> Option<Duration> {
        self.next_delay_at(Instant::now())
    }

    /// `ready` at a given moment.
    pub fn ready_at_time(&mut self, now: Instant) {
        self.ready_at.get_or_insert(now);
    }

    /// `next_delay` at a given moment.
    pub fn next_delay_at(&mut self, now: Instant) -> Option<Duration> {
        if self
            .ready_at
            .take()
            .is_some_and(|at| now.duration_since(at) >= STABLE)
        {
            self.failures = 0;
        }
        let delay = *RESTART_DELAYS_MS.get(self.failures)?;
        self.failures += 1;
        Some(Duration::from_millis(delay))
    }
}
