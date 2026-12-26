//! How long one step takes.

use fl_proto::task_progress::TaskEta;

const KEPT: usize = 9;
const RECENT: usize = 5;
const DEFAULT_MS: f64 = 20_000.0;

/// Separate durations for productive turns and reported items. Only the latter have an ETA.
#[derive(Debug, Clone, Default)]
pub(super) struct StepPace {
    samples: Vec<f64>,
}

impl StepPace {
    pub fn record(&mut self, duration_ms: f64, units: u64) {
        if duration_ms <= 0.0 || units == 0 {
            return;
        }
        self.samples.push(duration_ms / units as f64);
        if self.samples.len() > KEPT {
            self.samples.remove(0);
        }
    }

    /// The median, within two seconds and ten minutes.
    pub fn typical(&self) -> f64 {
        let mut sorted = self.samples.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted.get(sorted.len() / 2).copied().unwrap_or(DEFAULT_MS);
        median.clamp(2_000.0, 600_000.0)
    }

    /// The time for the items that are left, when the current one runs for `elapsed` already.
    pub fn eta(&self, remaining: u64, elapsed: f64) -> Option<TaskEta> {
        let recent = &self.samples[self.samples.len().saturating_sub(RECENT)..];
        if recent.len() < 2 || remaining == 0 {
            return None;
        }
        let project = |ms: f64| ((remaining - 1) as f64 * ms + (ms - elapsed).max(0.0)).round();
        let high_ms = project(recent.iter().copied().fold(f64::MIN, f64::max));
        let low_ms = project(recent.iter().copied().fold(f64::MAX, f64::min));
        (high_ms > 0.0).then_some(TaskEta { low_ms, high_ms })
    }
}
