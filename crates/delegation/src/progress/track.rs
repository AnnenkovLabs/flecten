//! The position of the bar from work alone.

use fl_proto::task_progress::{TASK_PROGRESS_CAP, TaskProgress, TaskProgressStatus, TaskUnit};

// shortcut: the cold-start scale and the review reserve are display priors, not measured task
// sizes; calibrate them on held-out traces once there are enough. Activity and elapsed time are
// never reported as confirmed coverage.
const DEFAULT_ROUNDS: u64 = 6;
const WORK_SHARE: f64 = 0.85;
const SAMPLE_LIMIT: usize = 21;

/// How many rounds the finished tasks of this chat took. No extra reads, no content kept.
#[derive(Debug, Clone, Default)]
pub struct ActivityHistory {
    samples: Vec<u64>,
}

impl ActivityHistory {
    /// Counts a task when it is complete.
    pub fn record(&mut self, progress: &TaskProgress) {
        if progress.status != TaskProgressStatus::Complete || progress.rounds == 0 {
            return;
        }
        self.samples.push(progress.rounds);
        if self.samples.len() > SAMPLE_LIMIT {
            self.samples.remove(0);
        }
    }

    /// The typical number of rounds, for `TaskProgressEstimator::new`.
    pub fn scale(&self) -> u64 {
        if self.samples.len() < 3 {
            return DEFAULT_ROUNDS;
        }
        let mut sorted = self.samples.clone();
        sorted.sort_unstable();
        sorted[sorted.len() / 2].max(2)
    }
}

/// A list of items the work reports about itself.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Scope {
    /// Steps or criteria.
    pub unit: TaskUnit,
    pub done: u64,
    pub total: u64,
    pub step: Option<String>,
}

impl Scope {
    fn open(&self) -> f64 {
        self.total.saturating_sub(self.done).max(1) as f64
    }
}

/// A scope is optional. A closed batch of useful actions is activity, not a deliverable.
#[derive(Debug)]
pub(super) struct WorkTrack {
    pub scope: Option<Scope>,
    credited: u64,
    base: f64,
    start_round: u64,
    scale: f64,
    pub rounds: u64,
    pub confirmed: f64,
    pub position: f64,
}

impl WorkTrack {
    pub fn new(scale: u64, prior: Option<&TaskProgress>) -> Self {
        let rounds = prior.map_or(0, |prior| prior.rounds);
        let value = prior.map_or(0.0, |prior| prior.value);
        let scope = prior.and_then(|prior| {
            let detail = prior.detail?;
            let total = detail.total.filter(|total| *total > 0)?;
            matches!(detail.unit, TaskUnit::Criteria | TaskUnit::Steps).then(|| Scope {
                unit: detail.unit,
                done: detail.done,
                total,
                step: prior.step.clone(),
            })
        });
        Self {
            credited: scope.as_ref().map_or(0, |scope| scope.done),
            scope,
            base: value,
            start_round: rounds,
            scale: scale as f64,
            rounds,
            confirmed: prior.map_or(0.0, |prior| prior.confirmed),
            position: value,
        }
    }

    pub fn is_unit(&self, unit: TaskUnit) -> bool {
        self.scope.as_ref().is_some_and(|scope| scope.unit == unit)
    }

    /// Where work alone ends; the rest belongs to the review.
    pub fn limit(&self) -> f64 {
        self.base + (TASK_PROGRESS_CAP - self.base) * WORK_SHARE
    }

    pub fn reopen(&mut self, shown: f64) {
        self.base = shown;
        self.position = shown;
        self.start_round = self.rounds;
        self.scope = None;
        self.credited = 0;
    }

    /// Takes a report and gives the number of newly finished items. A repeated report or a smaller
    /// total alone earns nothing.
    pub fn report(&mut self, next: Scope, shown: f64) -> u64 {
        if self.is_unit(TaskUnit::Criteria) && next.unit == TaskUnit::Steps {
            return 0;
        }
        if next.total == 0 {
            self.scope = None;
            return 0;
        }
        if !self.is_unit(next.unit) {
            self.credited = 0;
        }
        let was_done = self
            .scope
            .as_ref()
            .is_some_and(|scope| scope.done == scope.total);
        if was_done && next.total > next.done {
            self.base = shown;
            self.position = shown;
        }
        let finished = next.done.saturating_sub(self.credited);
        self.credited = self.credited.max(next.done);
        if finished > 0 {
            let left = finished + next.total.saturating_sub(next.done);
            self.confirmed += (self.limit() - self.confirmed) * finished as f64 / left as f64;
            self.position = self.position.max(self.confirmed);
        }
        self.scope = Some(next);
        finished
    }

    pub fn round(&mut self) {
        self.rounds += 1;
        self.position = self.position.max(self.activity(self.rounds));
    }

    /// A long sequence of searches cannot finish the task or even close an open criterion.
    fn activity(&self, rounds: u64) -> f64 {
        let n = rounds.saturating_sub(self.start_round) as f64;
        let room = self.scope.as_ref().map_or(1.0, |scope| 1.0 / scope.open());
        let floor = self.confirmed.max(self.base);
        floor + (self.limit() - floor) * room * (n / (n + self.scale))
    }

    /// Where the next step would take the bar.
    pub fn next(&self) -> f64 {
        match &self.scope {
            None => self.activity(self.rounds + 1),
            Some(scope) => self.confirmed + (self.limit() - self.confirmed) / scope.open(),
        }
    }
}
