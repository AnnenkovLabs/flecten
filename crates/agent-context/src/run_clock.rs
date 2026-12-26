//! The time of a run: its pace, its target and the moment it stops.

use std::sync::Arc;
use std::time::Instant;

use fl_base::prompt;
use fl_base::strings::fill;
use fl_base::time::{duration_text, local_date_time, now_ms};
use fl_ports::{BudgetLimits, ClockView, Pace, PaceMode, RunClock};
use fl_proto::reasoning_effort::ReasoningEffort;

const SPRINT_SECONDS: f64 = 120.0;

/// Where a clock reads the time, in milliseconds.
#[derive(Clone)]
pub struct TimeSource {
    /// Never goes back; only differences count.
    pub monotonic: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Epoch time.
    pub wall: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl Default for TimeSource {
    fn default() -> Self {
        let start = Instant::now();
        Self {
            monotonic: Arc::new(move || {
                u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
            }),
            wall: Arc::new(now_ms),
        }
    }
}

/// One monotonic clock for a run. An assignment of a Worker keeps it through reviews and recovery;
/// every other run starts its own.
///
/// A sprint aims at its time and works past it, because half a result is slower than a late one.
/// Standard time and the ceiling from the settings stop the run.
#[derive(Clone)]
pub struct PacedClock {
    mode: PaceMode,
    start: u64,
    target: Option<u64>,
    stop: Option<u64>,
    time: TimeSource,
}

impl PacedClock {
    /// `ceiling` is the limit of the settings in milliseconds.
    pub fn new(pace: Pace, ceiling: Option<u64>) -> Self {
        Self::with_time(pace, ceiling, TimeSource::default())
    }

    /// `new` with a given source of time.
    pub fn with_time(pace: Pace, ceiling: Option<u64>, time: TimeSource) -> Self {
        let mode = pace.mode.unwrap_or(PaceMode::Standard);
        let usual = (mode == PaceMode::Sprint).then_some(SPRINT_SECONDS);
        let seconds = pace.seconds.or(usual);
        // `as` turns a time beyond the range into its largest value.
        let target = seconds.map(|seconds| (seconds * 1000.0) as u64);
        Self::start(mode, target, ceiling, time)
    }

    fn start(mode: PaceMode, target: Option<u64>, ceiling: Option<u64>, time: TimeSource) -> Self {
        let target = match (target, ceiling) {
            (Some(target), Some(ceiling)) => Some(target.min(ceiling)),
            (target, ceiling) => target.or(ceiling),
        };
        Self {
            mode,
            start: (time.monotonic)(),
            target,
            stop: match mode {
                PaceMode::Sprint => ceiling,
                PaceMode::Standard => target,
            },
            time,
        }
    }

    fn elapsed(&self) -> u64 {
        (self.time.monotonic)().saturating_sub(self.start)
    }

    fn fill_time(&self, template: &str, ms: u64) -> String {
        let whole = i64::try_from(ms.div_ceil(1000).saturating_mul(1000)).unwrap_or(i64::MAX);
        let end = (self.time.wall)().saturating_add(i64::try_from(ms).unwrap_or(i64::MAX));
        fill(
            template,
            &[
                ("duration", &duration_text(whole)),
                ("deadline", &local_date_time(end)),
            ],
        )
        .into_owned()
    }
}

/// `42s`, `1m5s`, `3h0m`.
fn short(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, seconds) => format!("{seconds}s"),
        (0, minutes, seconds) => format!("{minutes}m{seconds}s"),
        (hours, minutes, _) => format!("{hours}h{minutes}m"),
    }
}

impl RunClock for PacedClock {
    fn view(&self) -> ClockView {
        let elapsed_ms = self.elapsed();
        let over = self.target.map(|target| elapsed_ms.saturating_sub(target));
        ClockView {
            mode: self.mode,
            elapsed_ms,
            left_ms: self.target.map(|target| target.saturating_sub(elapsed_ms)),
            over_ms: over.filter(|over| *over > 0),
        }
    }

    fn stop_ms(&self) -> Option<u64> {
        self.stop.map(|stop| stop.saturating_sub(self.elapsed()))
    }

    fn limits(&self, base: BudgetLimits) -> BudgetLimits {
        let stops = self.stop_ms().into_iter().chain(base.max_wall_clock_ms);
        BudgetLimits {
            max_wall_clock_ms: stops.min(),
            ..base
        }
    }

    fn child(&self) -> Arc<dyn RunClock> {
        Arc::new(Self::start(
            self.mode,
            self.view().left_ms,
            self.stop_ms(),
            self.time.clone(),
        ))
    }

    fn brief(&self) -> Option<String> {
        let left = self.view().left_ms?;
        if self.mode == PaceMode::Standard {
            return Some(self.fill_time(&prompt!("time/limit.md", trim), left));
        }
        let target = if left > 0 {
            self.fill_time(&prompt!("time/target.md", trim), left)
        } else {
            prompt!("time/overdue.md", trim).into_owned()
        };
        let text = fill(&prompt!("time/sprint.md", trim), &[("target", &target)]).into_owned();
        Some(match self.stop_ms() {
            Some(stop) => {
                let stop = self.fill_time(&prompt!("time/stop.md", trim), stop);
                format!("{text}\n\n{stop}")
            }
            None => text,
        })
    }

    fn effort(
        &self,
        base: Option<ReasoningEffort>,
        levels: Option<&[ReasoningEffort]>,
    ) -> Option<ReasoningEffort> {
        let base = base?;
        if self.mode == PaceMode::Standard {
            return Some(base);
        }
        let levels = levels.unwrap_or(ReasoningEffort::ALL);
        let lower = levels.iter().copied().filter(|level| *level < base).max();
        Some(lower.unwrap_or(base))
    }

    fn stamp(&self) -> String {
        let view = self.view();
        let left = view.left_ms.map(|left| short(left.div_ceil(1000)));
        let over = view
            .over_ms
            .map(|over| format!(", over={}", short(over / 1000)));
        format!(
            "[time: now={}, elapsed={}, left={}{}, mode={}]",
            local_date_time((self.time.wall)()),
            short(view.elapsed_ms / 1000),
            left.as_deref().unwrap_or("unlimited"),
            over.unwrap_or_default(),
            self.mode.as_str()
        )
    }
}
