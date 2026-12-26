use fl_base::json::JsonObject;
use fl_proto::check::some;
use fl_proto::compaction::CompactionProgress;
use fl_proto::image_generation::ImageProgress;
use fl_proto::model_choice::ModelChoice;
use fl_proto::question::{PendingQuestion, QuestionResolution};
use fl_proto::session_state::SessionState;
use fl_proto::subagents::{SubagentInfo, SubagentResult, SubagentUpdate};
use fl_proto::task_progress::TaskProgress;
use fl_proto::worker_assignment::WorkerAcceptance;
use fl_proto_services::twin_activity::TwinActivity;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Event;
use super::payload::{
    ContextCompacted, ErrorEvent, MessageFinished, NoticeApplied, RetryFailureKind, SessionStarted,
    SteerApplied, SummaryStage, TitleSource, UsagePurpose, UsageSource,
};
use super::read::{budget, stamp};
use crate::approval::{ApprovalChoice, ApprovalResolver, PendingApprovalView, SessionGrant};
use crate::hooks::HookRun;
use crate::job::JobView;
use crate::memory_command::MemoryDelivery;
use crate::number::{count, whole};
use crate::prompt_stamp::PromptStamp;
use crate::provider::ProviderResponse;
use crate::run_result::{BudgetView, RunResult};
use crate::tool::{ToolCall, ToolResult};
use crate::usage::Usage;

/// Declares the events once: `"wire.name" Variant { required; optional }`, `Variant(payload)` or a
/// bare `Variant`. Beside the enum it makes the two serde definitions that `read` and `write` use.
macro_rules! event_kinds {
    ($(
        $(#[doc = $doc:literal])*
        $name:literal $variant:ident
            $({
                $($(#[serde $serde:tt])* $field:ident: $type:ty),*
                $(; $($(#[serde $opt_serde:tt])* $opt:ident: $opt_type:ty),+)? $(,)?
            })?
            $(($payload:ty))?
    ),+ $(,)?) => {
        /// What happened. Each kind has a type name on the wire.
        #[derive(Debug, Clone, PartialEq)]
        pub enum EventKind {
            $(
                $(#[doc = $doc])*
                $variant $({ $($field: $type,)* $($($opt: Option<$opt_type>,)+)? })? $(($payload))?,
            )+
            /// An event of a newer version: the whole object, type and session included.
            Unknown(JsonObject),
        }

        /// Every type this version knows.
        pub const EVENT_TYPES: &[&str] = &[$($name),+];

        /// The known type with this name.
        pub(super) fn known_type(name: &str) -> Option<&'static str> {
            match name { $($name => Some($name),)+ _ => None }
        }

        impl EventKind {
            /// The type on the wire, such as `tool.started`.
            pub fn name(&self) -> &str {
                match self {
                    $(EventKind::$variant { .. } => $name,)+
                    EventKind::Unknown(object) => object.get("type").and_then(Value::as_str).unwrap_or_default(),
                }
            }
        }

        /// The fields of an event without its type.
        #[derive(Serialize)]
        #[serde(remote = "EventKind", untagged, rename_all_fields = "camelCase")]
        pub(super) enum BodyDef {
            $($variant $({
                $($(#[serde $serde])* $field: $type,)*
                $($($(#[serde $opt_serde])* #[serde(skip_serializing_if = "Option::is_none")] $opt: Option<$opt_type>,)+)?
            })? $(($payload))?,)+
            Unknown(JsonObject),
        }

        /// The fields of an event whose type is already known.
        #[derive(Deserialize)]
        #[serde(remote = "EventKind", rename_all_fields = "camelCase")]
        #[allow(dead_code)]
        pub(super) enum FieldsDef {
            $(#[serde(rename = $name)] $variant $({
                $($(#[serde $serde])* $field: $type,)*
                $($($(#[serde $opt_serde])* $opt: Option<$opt_type>,)+)?
            })? $(($payload))?,)+
        }
    };
}

event_kinds! {
    "subagent.update" SubagentUpdate { update: SubagentUpdate },
    "task.progress" TaskProgress { progress: Box<TaskProgress> },
    "guard.stuck" GuardStuck,
    "verification.finished" VerificationFinished { exit_code: Option<i64> },
    "task.budget" TaskBudget { #[serde(deserialize_with = "budget")] budget: Box<BudgetView> },
    "usage.unavailable" UsageUnavailable { ; purpose: UsagePurpose, provider: String, model: String },
    "context.summary.failed" ContextSummaryFailed { stage: SummaryStage, reason: String },
    "provider.response" ProviderResponse { response: Box<ProviderResponse> },
    "history.edited" HistoryEdited {
        branch_id: String,
        parent_branch_id: String,
        message_id: String,
        target_sequence: u64
    },
    "history.selected" HistorySelected { branch_id: String },
    "model.selected" ModelSelected(ModelChoice),
    "worker.acceptance" WorkerAcceptance { acceptance: Box<WorkerAcceptance> },
    "twin.activity" TwinActivity { activity: Box<TwinActivity> },
    "memory.context" MemoryContext(MemoryDelivery),
    "input.translated" InputTranslated {
        input: String,
        language: String;
        #[serde(default, deserialize_with = "stamp")] system: Box<PromptStamp>
    },
    "translation.failed" TranslationFailed { message: String },
    "session.state" SessionState { state: Box<SessionState> },
    "session.started" SessionStarted(Box<SessionStarted>),
    "turn.started" TurnStarted { #[serde(deserialize_with = "count")] turn: u64 },
    /// Durable position of the first visible text fragment, before concurrent Worker calls.
    "message.started" MessageStarted,
    "message.delta" MessageDelta { text: String },
    "reasoning.delta" ReasoningDelta { text: String },
    "message.finished" MessageFinished(Box<MessageFinished>),
    "message.reset" MessageReset { reason: String },
    /// Failover: a fallback model answers because the configured one failed with `reason`.
    "model.fallback" ModelFallback { provider: String, model: String, reason: String },
    /// The request failed and goes out again at `until`; transient, never written to disk.
    "provider.retry" ProviderRetry {
        kind: RetryFailureKind,
        #[serde(deserialize_with = "count")] attempt: u64,
        #[serde(deserialize_with = "count")] delay_ms: u64,
        #[serde(deserialize_with = "whole")] until: i64,
        reason: String
    },
    "tool_call.progress" ToolCallProgress {
        #[serde(deserialize_with = "count")] index: u64;
        name: String,
        delta: String
    },
    "tool.output" ToolOutput { call_id: String, text: String; image: Box<ImageProgress> },
    "tool.started" ToolStarted { call: ToolCall },
    "tool.explained" ToolExplained { call_id: String, explanation: String },
    "session.titled" SessionTitled { title: String, source: TitleSource },
    "tool.finished" ToolFinished { call: ToolCall, result: Box<ToolResult> },
    "steer.applied" SteerApplied(Box<SteerApplied>),
    /// A harness notice reached the model, for example a finished background job.
    "notice.applied" NoticeApplied(Box<NoticeApplied>),
    /// Time, elapsed and remaining, as the model read it after the last result of a tool batch.
    "clock.applied" ClockApplied { text: String },
    "job.started" JobStarted { job: Box<JobView> },
    /// `notify`: the user asked to hear about finished jobs (terminal.notifyOnExit).
    "job.finished" JobFinished {
        job: Box<JobView>,
        notify: bool;
        #[serde(default, deserialize_with = "some")] checkpoint: Value
    },
    "budget" Budget { #[serde(deserialize_with = "budget")] budget: Box<BudgetView> },
    /// The sidecar stopped while this run was active; the run can be resumed.
    "run.interrupted" RunInterrupted { #[serde(deserialize_with = "whole")] at: i64, reason: String },
    "context.compaction" ContextCompaction(CompactionProgress),
    "context.compacted" ContextCompacted(Box<ContextCompacted>),
    "context.rewound" ContextRewound { summary: String, next: String; focus: String },
    "context.usage" ContextUsage {
        #[serde(deserialize_with = "count")] used: u64,
        #[serde(deserialize_with = "count")] window: u64,
        #[serde(deserialize_with = "count")] reserve: u64,
        source: UsageSource
    },
    "usage" Usage {
        usage: Usage;
        purpose: UsagePurpose,
        provider: String,
        model: String,
        #[serde(serialize_with = "fl_base::json::js_f64_opt")] duration_ms: f64
    },
    "hook.finished" HookFinished { hook: Box<HookRun> },
    "turn.finished" TurnFinished { #[serde(deserialize_with = "count")] turn: u64, reason: String },
    "session.finished" SessionFinished { result: Box<RunResult> },
    /// A tool call waits for the user's answer; it is denied at `expires_at`.
    "approval.requested" ApprovalRequested { approval: Box<PendingApprovalView> },
    "approval.resolved" ApprovalResolved {
        id: String,
        choice: ApprovalChoice,
        by: ApprovalResolver;
        feedback: String,
        session_grant: Box<SessionGrant>
    },
    "question.requested" QuestionRequested { question: PendingQuestion },
    "question.resolved" QuestionResolved { resolution: QuestionResolution },
    /// Plan mode of the chat: nothing may be changed while it is on.
    "plan.changed" PlanChanged { active: bool; approved: String },
    "error" Error(Box<ErrorEvent>),
    "subagent.started" SubagentStarted { subagent: SubagentInfo },
    "subagent.event" SubagentEvent { id: String, event: Box<Event> },
    "subagent.finished" SubagentFinished { id: String, result: Box<SubagentResult>, cancelled: bool },
    /// What happens in the Worker of this chat.
    "worker.event" WorkerEvent { event: Box<Event> },
}
