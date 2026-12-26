//! Turns what is known about a task into the snapshot the interface shows.

use fl_base::utf16;
use fl_proto::task_progress::{
    EstimateConfidence, TASK_PROGRESS_CAP, TaskAttention, TaskAttentionKind, TaskBasis, TaskCheck,
    TaskEstimate, TaskPhase, TaskProgress, TaskProgressStatus, TaskUnit, is_task_progress_settled,
    project_task_progress,
};

use super::observation::{ProgressObservation, TaskOutcome};
use super::pace::StepPace;
use super::proof::{ProofLedger, TaskGate};
use super::snapshot::same;
use super::track::{Scope, WorkTrack};

const MAX_STEP: usize = 240;
/// Failures in a row that say the work is stuck.
const FAILURES: u32 = 3;

/// The progress of one task. Evidence and the position of the bar have separate floors; no clock
/// and no model can pass a gate.
#[derive(Debug)]
pub struct TaskProgressEstimator {
    pub(super) track: WorkTrack,
    pub(super) proof: ProofLedger,
    pub(super) round_pace: StepPace,
    pub(super) item_pace: StepPace,
    pub(super) status: TaskProgressStatus,
    pub(super) reviewing: bool,
    pub(super) productive: bool,
    pub(super) failures: u32,
    pub(super) attention: Option<TaskAttention>,
    pub(super) wait: Option<TaskAttention>,
    pub(super) estimate: Option<TaskEstimate>,
    pub(super) clock_at: i64,
    pub(super) active_ms: f64,
    pub(super) item_ms: f64,
    pub(super) round_ms: f64,
    pub(super) emitted: TaskProgress,
}

impl TaskProgressEstimator {
    /// Starts a task at the time `at`, or goes on from the snapshot of an earlier run. `scale` is
    /// that of `ActivityHistory`.
    pub fn new(task_id: &str, at: i64, prior: Option<&TaskProgress>, scale: u64) -> Self {
        let mut estimator = Self {
            track: WorkTrack::new(scale, prior),
            proof: ProofLedger::new(prior),
            round_pace: StepPace::default(),
            item_pace: StepPace::default(),
            status: TaskProgressStatus::Running,
            reviewing: false,
            productive: false,
            failures: 0,
            attention: None,
            wait: None,
            estimate: None,
            clock_at: at,
            active_ms: prior.map_or(0.0, |prior| prior.active_ms),
            item_ms: 0.0,
            round_ms: 0.0,
            emitted: TaskProgress {
                task_id: task_id.to_owned(),
                revision: prior.map_or(0, |prior| prior.revision),
                status: TaskProgressStatus::Running,
                phase: TaskPhase::Working,
                basis: TaskBasis::Activity,
                rounds: 0,
                check: TaskCheck::Absent,
                reviewed: false,
                estimate: None,
                value: 0.0,
                confirmed: 0.0,
                at,
                started_at: prior.map_or(at, |prior| prior.started_at),
                active_ms: 0.0,
                drift: None,
                detail: None,
                step: None,
                attention: None,
                eta: None,
            },
        };
        let revision = prior.map_or(0, |prior| prior.revision + 1);
        estimator.emitted = estimator.snapshot(prior.map_or(0.0, |prior| prior.value), revision);
        estimator
    }

    pub fn progress(&self) -> &TaskProgress {
        &self.emitted
    }

    /// Takes one observation and gives the new snapshot, or nothing when the task looks the same.
    pub fn observe(&mut self, seen: ProgressObservation, at: i64) -> Option<&TaskProgress> {
        if is_task_progress_settled(self.emitted.status) {
            return None;
        }
        let at = at.max(self.clock_at);
        let shown = project_task_progress(&self.emitted, at).value;
        let elapsed = (at - self.clock_at) as f64;
        self.clock_at = at;
        if self.status == TaskProgressStatus::Running {
            self.active_ms += elapsed;
            self.item_ms += elapsed;
            self.round_ms += elapsed;
        }
        self.apply(seen, shown);
        let next = self.snapshot(shown, self.emitted.revision + 1);
        if next.value == shown && same(&self.emitted, &next) {
            return None;
        }
        self.emitted = next;
        Some(&self.emitted)
    }

    fn apply(&mut self, seen: ProgressObservation, shown: f64) {
        use ProgressObservation as Seen;
        match seen {
            Seen::Edited { paths } => {
                self.proof.edit(paths);
                self.productive = true;
            }
            Seen::Activity => self.productive = true,
            Seen::Round => self.round(),
            Seen::Estimate {
                percent,
                confidence,
            } => self.estimated(percent, confidence, shown),
            Seen::ToolFailed => {
                self.failures += 1;
                if self.failures >= FAILURES && self.attention.is_none() {
                    self.attend(TaskAttentionKind::Failing, None);
                }
            }
            Seen::Planned {
                completed,
                remaining,
                step,
                unit,
            } => {
                let step = step
                    .filter(|step| !step.is_empty())
                    .map(|step| utf16::head(&step, MAX_STEP).to_owned());
                self.planned(
                    Scope {
                        unit,
                        done: completed,
                        total: completed + remaining,
                        step,
                    },
                    shown,
                );
            }
            Seen::Checked { passed: false } => {
                self.proof.check = TaskCheck::Failed;
                self.attend(TaskAttentionKind::CheckFailed, None);
            }
            Seen::Checked { passed: true } => {
                self.proof.check = TaskCheck::Passed;
                self.productive = true;
                self.recover(TaskAttentionKind::CheckFailed);
            }
            Seen::Claimed => {
                self.reviewing = true;
                self.attention = None;
            }
            Seen::Gate {
                gate: TaskGate::Criteria,
                passed,
            } => self.proof.criteria = Some(passed),
            Seen::Gate {
                gate: TaskGate::Review,
                passed,
            } => self.proof.reviewed = passed,
            Seen::Reopened { reason } => {
                self.reviewing = false;
                self.productive = false;
                self.proof.reopen();
                self.track.reopen(shown);
                self.item_pace = StepPace::default();
                self.round_ms = 0.0;
                self.item_ms = 0.0;
                self.estimate = None;
                self.attend(reason, None);
            }
            Seen::Attention { kind, until } => {
                if kind == TaskAttentionKind::Looping {
                    self.productive = false;
                }
                self.attend(kind, until);
            }
            Seen::Recovered { kind } => self.recover(kind),
            Seen::Waiting { kind } => {
                self.status = TaskProgressStatus::Waiting;
                self.wait = Some(TaskAttention {
                    kind,
                    since: self.clock_at,
                    until: None,
                });
            }
            Seen::Resumed => {
                self.status = TaskProgressStatus::Running;
                self.wait = None;
            }
            Seen::Settled { outcome } => self.settle(outcome),
        }
    }

    fn round(&mut self) {
        if self.productive && !self.reviewing && self.status == TaskProgressStatus::Running {
            self.failures = 0;
            // Only a passed check answers a failed one.
            self.attention = self
                .attention
                .filter(|now| now.kind == TaskAttentionKind::CheckFailed);
            self.track.round();
            self.round_pace.record(self.round_ms, 1);
            self.round_ms = 0.0;
        }
        self.productive = false;
    }

    fn estimated(&mut self, percent: u8, confidence: EstimateConfidence, shown: f64) {
        let running = self.status == TaskProgressStatus::Running;
        if self.reviewing || !running || self.attention.is_some() {
            return;
        }
        self.estimate = Some(TaskEstimate {
            percent,
            confidence,
            at: self.clock_at,
        });
        let bound = if self.track.scope.is_some() {
            self.track.next()
        } else {
            self.track.limit()
        };
        // A single optimistic answer cannot spend the rest of the display range.
        let step = if confidence == EstimateConfidence::High {
            0.15
        } else {
            0.08
        };
        let position = bound.min(f64::from(percent) / 100.0).min(shown + step);
        self.track.position = self.track.position.max(position);
    }

    fn planned(&mut self, scope: Scope, shown: f64) {
        if self.track.is_unit(TaskUnit::Criteria) && scope.unit == TaskUnit::Steps {
            return;
        }
        if !self.track.is_unit(scope.unit) {
            self.item_ms = 0.0;
            self.item_pace = StepPace::default();
        }
        let finished = self.track.report(scope, shown);
        if finished > 0 {
            self.item_pace.record(self.item_ms, finished);
            self.item_ms = 0.0;
            self.productive = true;
        }
    }

    fn settle(&mut self, outcome: TaskOutcome) {
        self.wait = None;
        self.attention = None;
        self.status = match outcome {
            TaskOutcome::Stopped => TaskProgressStatus::Stopped,
            TaskOutcome::Failed => TaskProgressStatus::Failed,
            TaskOutcome::Unconfirmed => TaskProgressStatus::Unverified,
            TaskOutcome::Approved => {
                self.reviewing = true;
                let (done, total) = self.proof.gates();
                self.track.position = if done == total {
                    1.0
                } else {
                    TASK_PROGRESS_CAP
                };
                if done == total {
                    TaskProgressStatus::Complete
                } else {
                    TaskProgressStatus::Unverified
                }
            }
        };
    }

    fn attend(&mut self, kind: TaskAttentionKind, until: Option<i64>) {
        let since = self
            .attention
            .filter(|now| now.kind == kind)
            .map_or(self.clock_at, |now| now.since);
        self.attention = Some(TaskAttention { kind, since, until });
    }

    fn recover(&mut self, kind: TaskAttentionKind) {
        self.attention = self.attention.filter(|now| now.kind != kind);
    }
}
