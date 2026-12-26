//! What can be known about a task.

use fl_proto::task_progress::{EstimateConfidence, TaskAttentionKind, TaskUnit};

use super::proof::TaskGate;

/// How a task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOutcome {
    Approved,
    Unconfirmed,
    Stopped,
    Failed,
}

/// One thing that is known about a task.
#[derive(Debug, Clone, PartialEq)]
pub enum ProgressObservation {
    /// A useful action.
    Activity,
    /// A turn with tool calls ended.
    Round,
    ToolFailed,
    /// The author calls the result finished.
    Claimed,
    /// The person answered.
    Resumed,
    Edited {
        paths: Vec<String>,
    },
    Checked {
        passed: bool,
    },
    /// The state of a list of steps, or of acceptance criteria.
    Planned {
        completed: u64,
        remaining: u64,
        step: Option<String>,
        unit: TaskUnit,
    },
    /// What the model thinks.
    Estimate {
        percent: u8,
        confidence: EstimateConfidence,
    },
    Gate {
        gate: TaskGate,
        passed: bool,
    },
    /// More work after a claim; the reason is `Repairing` or `Revising`.
    Reopened {
        reason: TaskAttentionKind,
    },
    Attention {
        kind: TaskAttentionKind,
        until: Option<i64>,
    },
    /// What `Attention` said is over.
    Recovered {
        kind: TaskAttentionKind,
    },
    /// The person has to answer: `Approval` or `Question`.
    Waiting {
        kind: TaskAttentionKind,
    },
    Settled {
        outcome: TaskOutcome,
    },
}
