//! The snapshot the interface shows.

use fl_proto::task_progress::{
    TASK_PROGRESS_CAP, TaskBasis, TaskDetail, TaskDrift, TaskPhase, TaskProgress,
    TaskProgressStatus, TaskUnit,
};

use super::estimator::TaskProgressEstimator;
use super::track::Scope;

impl TaskProgressEstimator {
    pub(super) fn snapshot(&self, shown: f64, revision: u64) -> TaskProgress {
        let Self {
            track,
            proof,
            reviewing,
            ..
        } = self;
        let scope = track.scope.as_ref();
        let complete = self.status == TaskProgressStatus::Complete;
        let confirmed = if complete { 1.0 } else { track.confirmed };
        let reserve = if *reviewing { track.limit() } else { 0.0 };
        let value = shown.max(track.position).max(confirmed).max(reserve);
        let attention = self.wait.or(self.attention);
        let moving = self.status == TaskProgressStatus::Running && attention.is_none();
        let next = if *reviewing {
            TASK_PROGRESS_CAP
        } else {
            track.next()
        };
        let ceiling = TASK_PROGRESS_CAP.min(value + (next - value) * 0.8);
        let listed = scope.filter(|_| !reviewing);
        let detail = if *reviewing {
            let (done, total) = proof.gates();
            TaskDetail {
                unit: TaskUnit::Gates,
                done,
                total: Some(total),
            }
        } else if let Some(scope) = scope {
            TaskDetail {
                unit: scope.unit,
                done: scope.done,
                total: Some(scope.total),
            }
        } else if proof.files() > 0 {
            TaskDetail {
                unit: TaskUnit::Files,
                done: proof.files(),
                total: None,
            }
        } else {
            TaskDetail {
                unit: TaskUnit::Rounds,
                done: track.rounds,
                total: None,
            }
        };
        let pace = if listed.is_some() {
            &self.item_pace
        } else {
            &self.round_pace
        };
        let left = |scope: &Scope| scope.total.saturating_sub(scope.done);
        TaskProgress {
            task_id: self.emitted.task_id.clone(),
            revision,
            status: self.status,
            phase: if *reviewing {
                TaskPhase::Reviewing
            } else {
                TaskPhase::Working
            },
            basis: match scope {
                _ if *reviewing => TaskBasis::Review,
                Some(scope) if scope.unit == TaskUnit::Criteria => TaskBasis::Criteria,
                Some(_) => TaskBasis::Steps,
                None if self.estimate.is_some() => TaskBasis::Model,
                None => TaskBasis::Activity,
            },
            rounds: track.rounds,
            check: proof.check,
            reviewed: proof.reviewed,
            estimate: self.estimate,
            value,
            confirmed,
            at: self.clock_at,
            started_at: self.emitted.started_at,
            active_ms: self.active_ms,
            drift: (moving && ceiling > value).then(|| TaskDrift {
                ceiling,
                tau_ms: pace.typical(),
            }),
            detail: Some(detail),
            step: listed.and_then(|scope| scope.step.clone()),
            attention,
            eta: listed
                .filter(|_| moving)
                .and_then(|scope| self.item_pace.eta(left(scope), self.item_ms)),
        }
    }
}

/// Whether two snapshots say the same, apart from the clock and what follows from it.
pub(super) fn same(prev: &TaskProgress, next: &TaskProgress) -> bool {
    let attention = |p: &TaskProgress| p.attention.map(|now| (now.kind, now.until));
    prev.status == next.status
        && prev.phase == next.phase
        && prev.basis == next.basis
        && prev.rounds == next.rounds
        && prev.step == next.step
        && attention(prev) == attention(next)
        && prev.detail == next.detail
        && prev.check == next.check
        && prev.reviewed == next.reviewed
        && prev.estimate == next.estimate
        && prev.confirmed == next.confirmed
}
