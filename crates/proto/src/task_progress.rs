//! How far the current task is.

use serde::{Deserialize, Deserializer, Serialize};

use crate::check::{ensure, len, number, opt_len, opt_number, range};
use crate::{Issue, Validate, parsed, str_enum};

/// Progress holds here until the harness has proof; only a verified finish reaches 1.
pub const TASK_PROGRESS_CAP: f64 = 0.95;

str_enum!(TaskPhase { Working = "working", Reviewing = "reviewing" });
str_enum!(TaskProgressStatus {
    Running = "running", Waiting = "waiting", Complete = "complete", Unverified = "unverified",
    Stopped = "stopped", Failed = "failed",
});
str_enum!(TaskAttentionKind {
    Approval = "approval", Question = "question", Retrying = "retrying", CheckFailed = "check_failed",
    Failing = "failing", Looping = "looping", Repairing = "repairing", Revising = "revising",
});
str_enum!(
    /// Activity has no denominator. Steps and criteria are counts, not estimates of effort.
    TaskBasis { Activity = "activity", Criteria = "criteria", Steps = "steps", Model = "model", Review = "review" }
);
str_enum!(TaskCheck { Absent = "absent", Required = "required", Passed = "passed", Failed = "failed" });
str_enum!(EstimateConfidence { Medium = "medium", High = "high" });
str_enum!(TaskUnit { Steps = "steps", Criteria = "criteria", Files = "files", Rounds = "rounds", Gates = "gates" });

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TaskEstimate {
    pub percent: u8,
    pub confidence: EstimateConfidence,
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDrift {
    #[serde(serialize_with = "number")]
    pub ceiling: f64,
    #[serde(serialize_with = "number")]
    pub tau_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TaskDetail {
    pub unit: TaskUnit,
    pub done: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TaskAttention {
    pub kind: TaskAttentionKind,
    pub since: i64,
    /// A provider may name its wait in fractions of a millisecond, and journals hold such times.
    #[serde(
        default,
        deserialize_with = "opt_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub until: Option<i64>,
}

fn opt_time<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    Ok(Option::<f64>::deserialize(deserializer)?.map(|time| time.round() as i64))
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskEta {
    #[serde(serialize_with = "number")]
    pub low_ms: f64,
    #[serde(serialize_with = "number")]
    pub high_ms: f64,
}

/// One snapshot, ordered by `revision` within a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgress {
    pub task_id: String,
    pub revision: u64,
    pub status: TaskProgressStatus,
    pub phase: TaskPhase,
    pub basis: TaskBasis,
    pub rounds: u64,
    pub check: TaskCheck,
    pub reviewed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimate: Option<TaskEstimate>,
    /// What the bar shows at `at`. It never decreases within a task.
    #[serde(serialize_with = "number")]
    pub value: f64,
    /// The part of `value` that finished steps, checks and gates account for.
    #[serde(serialize_with = "number")]
    pub confirmed: f64,
    pub at: i64,
    pub started_at: i64,
    /// Working time up to `at`; waits for the user are left out.
    #[serde(serialize_with = "number")]
    pub active_ms: f64,
    /// While running, the bar may approach `ceiling` with time constant `tauMs` and never pass it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drift: Option<TaskDrift>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<TaskDetail>,
    /// Optional plan item, never required for progress.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Why the task is not advancing normally; absent when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attention: Option<TaskAttention>,
    /// Working time left at `at`, as a range. Absent when there is no basis for one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta: Option<TaskEta>,
}

/// `task.progress`, `guard.stuck` and `verification.finished`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TaskProgressEvent {
    #[serde(rename = "task.progress", rename_all = "camelCase")]
    Progress {
        session_id: String,
        progress: Box<TaskProgress>,
    },
    #[serde(rename = "guard.stuck", rename_all = "camelCase")]
    Stuck { session_id: String },
    #[serde(rename = "verification.finished", rename_all = "camelCase")]
    VerificationFinished {
        session_id: String,
        #[serde(serialize_with = "opt_number")]
        exit_code: Option<f64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgressView {
    /// Position of the bar, from 0 to 1.
    pub value: f64,
    /// Whole percent already reached; 100 only for a complete task.
    pub percent: u8,
    pub elapsed_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta: Option<TaskEta>,
}

/// A settled task takes no more evidence; a later run continues from its value.
pub fn is_task_progress_settled(status: TaskProgressStatus) -> bool {
    use TaskProgressStatus::{Complete, Failed, Stopped, Unverified};
    matches!(status, Complete | Unverified | Stopped | Failed)
}

/// The bar at `now`. A running task approaches its drift ceiling exponentially, so every client
/// computes the same position from real events only.
pub fn project_task_progress(progress: &TaskProgress, now: i64) -> TaskProgressView {
    let running = progress.status == TaskProgressStatus::Running;
    let since = if running {
        (now - progress.at).max(0) as f64
    } else {
        0.0
    };
    let value = match progress.drift {
        Some(drift) if running && drift.ceiling > progress.value => {
            progress.value
                + (drift.ceiling - progress.value) * (1.0 - (-since / drift.tau_ms).exp())
        }
        _ => progress.value,
    };
    let eta = progress
        .eta
        .filter(|eta| running && eta.high_ms - since > 0.0)
        .map(|eta| TaskEta {
            low_ms: (eta.low_ms - since).max(0.0),
            high_ms: eta.high_ms - since,
        });
    TaskProgressView {
        value,
        // The epsilon keeps 0.95 at 95: binary floats put 0.95 * 100 just under it.
        percent: (value * 100.0 + 1e-6).floor() as u8,
        elapsed_ms: progress.active_ms + since,
        eta,
    }
}

impl Validate for TaskProgress {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.task_id, 1, 200, path, "taskId")?;
        if let Some(estimate) = &self.estimate {
            ensure(
                estimate.percent <= 95,
                path,
                "estimate.percent",
                "Too big: expected at most 95",
            )?;
        }
        range(self.value, 0.0, 1.0, path, "value")?;
        range(self.confirmed, 0.0, 1.0, path, "confirmed")?;
        range(self.active_ms, 0.0, f64::MAX, path, "activeMs")?;
        if let Some(drift) = &self.drift {
            range(drift.ceiling, 0.0, 1.0, path, "drift.ceiling")?;
            ensure(
                drift.tau_ms > 0.0,
                path,
                "drift.tauMs",
                "Expected a positive number",
            )?;
        }
        if let Some(detail) = &self.detail {
            ensure(
                detail.total != Some(0),
                path,
                "detail.total",
                "Expected a positive number",
            )?;
        }
        opt_len(&self.step, 0, 240, path, "step")?;
        if let Some(eta) = &self.eta {
            range(eta.low_ms, 0.0, f64::MAX, path, "eta.lowMs")?;
            range(eta.high_ms, 0.0, f64::MAX, path, "eta.highMs")?;
        }
        ensure(self.consistent(), path, "", "Invalid input")
    }
}

impl TaskProgress {
    fn consistent(&self) -> bool {
        let finished = if self.status == TaskProgressStatus::Complete {
            self.value == 1.0
                && self.confirmed == 1.0
                && self.reviewed
                && matches!(self.check, TaskCheck::Passed | TaskCheck::Absent)
        } else {
            self.value <= TASK_PROGRESS_CAP
        };
        let drift = self.drift.is_none_or(|drift| {
            self.status == TaskProgressStatus::Running
                && self.attention.is_none()
                && self.value <= drift.ceiling
                && drift.ceiling <= TASK_PROGRESS_CAP
        });
        self.confirmed <= self.value
            && finished
            && drift
            && self
                .detail
                .is_none_or(|d| d.total.is_none_or(|total| d.done <= total))
            && self.eta.is_none_or(|eta| eta.low_ms <= eta.high_ms)
    }
}

parsed!(TaskProgress);
