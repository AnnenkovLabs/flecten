use fl_base::error::LimitKind;
use fl_proto::actor::Actor;
use fl_proto::check::some;
use fl_proto::compaction::CompactionTrigger;
use fl_proto::difficulty::Difficulty;
use fl_proto::modules::ModuleReference;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::skills::SkillReference;
use fl_proto::str_enum;
use fl_proto_services::chats::StartedBy;
use fl_proto_services::lines::{LinesContext, LinesTaskMode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::origin::MessageOrigin;
use super::read::{opt_budget, stamp};
use crate::attachment::{AttachmentReference, AttachmentSnapshot};
use crate::context_reference::ContextReference;
use crate::context_summary::ContextSummary;
use crate::message::SentEffort;
use crate::message_time::{MessageTime, Surface};
use crate::number::{count, opt_count, opt_whole};
use crate::prompt_stamp::PromptStamp;
use crate::run_result::BudgetView;
use crate::tool::ToolCall;

str_enum!(
    /// `Talker` speaks with the user, `Worker` does the work.
    RunRole { Talker = "talker", Worker = "worker" }
);
str_enum!(
    /// What a request beside the main conversation was for.
    UsagePurpose {
        Translation = "translation", Vision = "vision", Compaction = "compaction", SmallTasks = "small_tasks", VrScene = "vr_scene",
        Progress = "progress",
    }
);
str_enum!(SummaryStage { Provider = "provider", Schema = "schema", Disabled = "disabled" });
str_enum!(TitleSource { Auto = "auto", User = "user" });
str_enum!(UsageSource { Estimate = "estimate", Provider = "provider" });
str_enum!(CompactionSource { Model = "model", Deterministic = "deterministic" });
str_enum!(
    /// Why a request failed, as far as another attempt goes.
    RetryFailureKind {
        RateLimit = "rate_limit", Quota5h = "quota_5h", QuotaWeekly = "quota_weekly", ModelQuota = "model_quota",
        Billing = "billing", Network = "network", Server = "server", Auth = "auth", Context = "context",
        BadRequest = "bad_request", ModelOutput = "model_output", Unknown = "unknown",
    }
);

/// Payload of `session.started`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStarted {
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<RunRole>,
    pub prompt: String,
    /// Exact text the model received when it differs from the prompt (slash expansion, attachments,
    /// memory).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// When the message reached the model. The model read `note` right after the message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<MessageTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AttachmentReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_snapshot: Option<AttachmentSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contexts: Option<Vec<ContextReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<SentEffort>,
    /// Share of the prompt that was dictated, 0 to 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_share: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<Surface>,
    /// Mode in force for this run; absent in chats that never left Standard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Version, hash and budget of the system prompt this run used.
    #[serde(
        default,
        deserialize_with = "stamp",
        skip_serializing_if = "Option::is_none"
    )]
    pub system: Option<Box<PromptStamp>>,
    /// Queue item this run came from; a restored queue never sends it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue_id: Option<String>,
    /// The run continues a task that a crash or restart interrupted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resumed: Option<bool>,
    /// The run continues stopped or failed work silently without adding a user message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continuation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<Actor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orchestrator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_by: Option<StartedBy>,
    #[serde(
        default,
        deserialize_with = "opt_budget",
        skip_serializing_if = "Option::is_none"
    )]
    pub budget: Option<BudgetView>,
    /// Set in the chat of a line and on the tasks a line started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<MessageOrigin>,
    /// What the person attached for the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<Vec<LinesContext>>,
    /// Plugin channel the message came through.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The id under which the line knows the message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// How a task of a line was to be done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<LinesTaskMode>,
}

/// The answer as the user reads it, when the model wrote it in another language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageDisplay {
    pub text: String,
    pub reasoning: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// Payload of `message.finished`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageFinished {
    pub text: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<MessageDisplay>,
    /// Opaque native response metadata needed to continue the same provider conversation.
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub complete: Option<bool>,
    /// Written by a line for itself: the person sees only what it says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private: Option<bool>,
}

/// Payload of `steer.applied`: a message that went into the running turn.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteerApplied {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<MessageTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<SentEffort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_share: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<Surface>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<Actor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orchestrator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AttachmentReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_snapshot: Option<AttachmentSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contexts: Option<Vec<ContextReference>>,
    /// Set in the chat of a line and on the tasks a line started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<MessageOrigin>,
    /// What the person attached for the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<Vec<LinesContext>>,
    /// Plugin channel the message came through.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The id under which the line knows the message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

/// Payload of `notice.applied`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeApplied {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_of: Option<String>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_references: Option<Vec<ModuleReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_references: Option<Vec<SkillReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AttachmentReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_snapshot: Option<AttachmentSnapshot>,
}

/// Payload of `context.compacted`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextCompacted {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<CompactionTrigger>,
    /// The model gave no summary, so the core built a simpler one itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<bool>,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_summary: Option<ContextSummary>,
    /// Time of the latest message inside `summary`.
    #[serde(
        default,
        deserialize_with = "opt_whole",
        skip_serializing_if = "Option::is_none"
    )]
    pub sent_at: Option<i64>,
    /// Mode restated inside `summary`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    /// Level in force; it becomes the base level of the chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<SentEffort>,
    #[serde(deserialize_with = "count")]
    pub pruned: u64,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub before: Option<u64>,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub after: Option<u64>,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub kept: Option<u64>,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub page: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<CompactionSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
}

/// Payload of `error`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorEvent {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// HTTP status of the provider.
    #[serde(
        default,
        deserialize_with = "opt_whole",
        skip_serializing_if = "Option::is_none"
    )]
    pub status: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<String>,
    /// Set when a provider limit ended the run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<LimitKind>,
    #[serde(
        default,
        deserialize_with = "opt_whole",
        skip_serializing_if = "Option::is_none"
    )]
    pub reset_at: Option<i64>,
}
