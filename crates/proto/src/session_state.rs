//! The authoritative snapshot of a session.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::actor::Actor;
use crate::check::{ensure, join, number, opt_number};
use crate::inline_images::InlineImage;
use crate::question::{PendingQuestion, QuestionResolution};
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(SessionPhase { Idle = "idle", Running = "running", Writing = "writing", Stopped = "stopped", Failed = "failed" });
str_enum!(ContextKind {
    Selection = "selection", Symbol = "symbol", Task = "task", PullRequest = "pull-request",
    McpResource = "mcp-resource", McpApp = "mcp-app", SummaryInteraction = "summary-interaction",
});
str_enum!(QueueMode { Queue = "queue", Steer = "steer" });
str_enum!(QueueState { Pending = "pending", Sending = "sending", Sent = "sent", Cancelled = "cancelled" });
str_enum!(ApprovalChoice {
    AllowOnce = "allow_once", AllowSession = "allow_session", AllowAlways = "allow_always", Deny = "deny",
});
str_enum!(ApprovalResolver { User = "user", Timeout = "timeout", Aborted = "aborted", Policy = "policy", Persistence = "persistence" });
str_enum!(JobStatus { Running = "running", Exited = "exited", Failed = "failed", Stopped = "stopped" });

/// Text attached to a queued message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionContext {
    pub kind: ContextKind,
    pub source: String,
    pub label: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueImage {
    /// SHA-256 of the bytes, 64 lowercase hex digits.
    pub id: String,
    pub media_type: String,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline: Option<InlineImage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedInput {
    pub id: String,
    pub text: String,
    pub mode: QueueMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<Actor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orchestrator: Option<String>,
    pub state: QueueState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispatched_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<QueueImage>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contexts: Option<Vec<SessionContext>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalRisk {
    pub id: String,
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalArgument {
    pub name: String,
    pub value: String,
}

/// A permission question waiting for an answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionApproval {
    pub id: String,
    // Old journals may lack what has a default here.
    #[serde(default)]
    pub action: String,
    pub tool: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub human_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risks: Option<Vec<ApprovalRisk>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(default)]
    pub created_at: i64,
    pub expires_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<ApprovalArgument>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalResolution {
    pub id: String,
    pub choice: ApprovalChoice,
    pub by: ApprovalResolver,
}

/// A background command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionJob {
    pub id: String,
    pub command: String,
    // Old journals may lack what has a default here.
    #[serde(default)]
    pub cwd: String,
    pub status: JobStatus,
    pub pid: Option<u32>,
    #[serde(default)]
    pub started_at: i64,
    pub finished_at: Option<i64>,
    #[serde(serialize_with = "number")]
    pub duration_ms: f64,
    #[serde(serialize_with = "opt_number")]
    pub exit_code: Option<f64>,
    pub signal: Option<String>,
    #[serde(default)]
    pub timed_out: bool,
    #[serde(default)]
    pub log_bytes: u64,
    pub error: Option<String>,
}

/// Versioned within one core handle's lifetime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionState {
    pub session_id: String,
    pub epoch: String,
    pub revision: u64,
    pub phase: SessionPhase,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_requested: Option<bool>,
    pub interrupted: bool,
    pub turns: u64,
    pub queue: Vec<QueuedInput>,
    pub approvals: Vec<SessionApproval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_resolutions: Option<Vec<ApprovalResolution>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<PendingQuestion>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question_resolutions: Option<Vec<QuestionResolution>>,
    /// Plan mode: nothing may be changed until the user approves a plan or ends it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planning: Option<bool>,
    pub jobs: Vec<SessionJob>,
}

/// Fifteen digits, a dash, eight digits, a dash: epochs that sort by age.
fn ordered(epoch: &str) -> bool {
    let bytes = epoch.as_bytes();
    bytes.len() >= 25
        && bytes[..25].iter().enumerate().all(|(i, b)| match i {
            15 | 24 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
}

/// Whether `next` may replace `current`: a response captured earlier cannot roll state back.
pub fn newer_session_state(
    current: Option<&SessionState>,
    next: &SessionState,
    retired_epochs: &HashSet<String>,
) -> bool {
    if retired_epochs.contains(&next.epoch) {
        return false;
    }
    let Some(current) = current.filter(|c| c.session_id == next.session_id) else {
        return true;
    };
    if current.epoch != next.epoch {
        return !(ordered(&current.epoch) && ordered(&next.epoch)) || next.epoch > current.epoch;
    }
    next.revision > current.revision
}

impl Validate for QueueImage {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let hex = self.id.len() == 64
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        ensure(hex, path, "id", "Invalid string")?;
        ensure(self.bytes > 0, path, "bytes", "Expected a positive number")?;
        self.inline.validate(&join(path, "inline"))
    }
}

impl Validate for QueuedInput {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.images.validate(&join(path, "images"))
    }
}

impl Validate for SessionState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.queue.validate(&join(path, "queue"))?;
        self.questions.validate(&join(path, "questions"))?;
        self.question_resolutions
            .validate(&join(path, "questionResolutions"))
    }
}

parsed!(QueuedInput, SessionState);
