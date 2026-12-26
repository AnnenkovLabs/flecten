//! The life of one compaction around its result.

use serde::{Deserialize, Serialize};

use crate::str_enum;

str_enum!(
    /// Who asked for a compaction.
    CompactionTrigger { Manual = "manual", Automatic = "automatic", Agent = "agent" }
);
str_enum!(CompactionStatus { Scheduled = "scheduled", Started = "started", Failed = "failed", Cancelled = "cancelled" });
str_enum!(
    /// Why a compaction failed or was cancelled: a code, never prose.
    CompactionReason {
        NothingToCompact = "nothing_to_compact", NoReduction = "no_reduction",
        SummarizeFailed = "summarize_failed", CircuitOpen = "circuit_open",
        InvalidBudget = "invalid_budget", Aborted = "aborted", HookDenied = "hook_denied",
        Trimmed = "trimmed", Interrupted = "interrupted", Error = "error",
    }
);
str_enum!(CompactAction { Cancel = "cancel", Check = "check" });

/// A start without a later `context.compacted` means the process stopped in between.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactionProgress {
    /// Ties the states of one compaction together.
    pub id: String,
    pub status: CompactionStatus,
    pub trigger: CompactionTrigger,
    /// Estimated tokens before, known once it starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<CompactionReason>,
    /// The error text behind reason `error`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Payload of the `context.compaction` event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionNotice {
    pub session_id: String,
    pub id: String,
    pub status: CompactionStatus,
    pub trigger: CompactionTrigger,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<CompactionReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl CompactionNotice {
    /// One state of a compaction as the window receives it.
    pub fn new(session_id: String, progress: CompactionProgress) -> CompactionNotice {
        let CompactionProgress {
            id,
            status,
            trigger,
            before,
            focus,
            reason,
            detail,
        } = progress;
        CompactionNotice {
            session_id,
            id,
            status,
            trigger,
            before,
            focus,
            reason,
            detail,
        }
    }
}

/// What `context.compacted` carries about the compaction it ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionEnd {
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<CompactionTrigger>,
    /// A simpler summary was made because the model gave none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<bool>,
}

/// The `context.compact` command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactCommand {
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// `cancel` drops a waiting request, `check` asks whether there is anything to compact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<CompactAction>,
}

/// Answer fields of `context.compact`, besides `compacted`, `scheduled` and `context`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompactReply {
    /// An idle compaction was already running.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<CompactionReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compactable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
}
