//! What a hook is told and what it answers.

use std::collections::BTreeMap;

use fl_base::json::JsonObject;
use fl_proto::str_enum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::approval::{PermissionAction, PermissionPolicy};

pub use fl_proto::hooks::{
    HookConfiguration, HookDecision, HookName, HookRun, HookSource, HooksConfig,
};

/// A configured hook and where it comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct HookDefinition {
    pub configuration: HookConfiguration,
    pub source: Option<HookSource>,
}

/// The hooks of a session, those of its modules included, in the order they run.
pub type HookDefinitions = BTreeMap<HookName, Vec<HookDefinition>>;

/// Whether an action may go on.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PermissionHookPayload {
    pub action: PermissionAction,
    pub policy: PermissionPolicy,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

str_enum!(CompactHookReason { Auto = "auto", Manual = "manual", Overflow = "overflow" });

/// A compaction before or after it ran.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactHookPayload {
    pub summary: String,
    pub reason: CompactHookReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_before: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_after: Option<u64>,
}

str_enum!(NotificationLevel { Info = "info", Warning = "warning", Error = "error" });

/// Something the user is told.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NotificationHookPayload {
    pub level: NotificationLevel,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

str_enum!(SubagentPhase { Start = "start", Stop = "stop" });

/// A subagent that starts or ended.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SubagentHookPayload {
    pub agent: String,
    pub phase: SubagentPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
}

/// One call of a batch.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BatchedTool {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
}

/// The tool calls of one turn.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolBatchHookPayload {
    pub tools: Vec<BatchedTool>,
    pub parallel: bool,
}

/// What a hook reads. Each event fills its own fields.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookInput {
    pub session_id: String,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_args: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission: Option<PermissionHookPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact: Option<CompactHookPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification: Option<NotificationHookPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagent: Option<SubagentHookPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_batch: Option<ToolBatchHookPayload>,
}

/// The answer of one hook.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<HookDecision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub additional_context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_input: Option<JsonObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_output: Option<String>,
}

/// The answers of all hooks of an event together.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HookOutcome {
    pub blocked: bool,
    pub reason: Option<String>,
    pub context: Vec<String>,
    pub updated_input: Option<JsonObject>,
    pub updated_output: Option<String>,
    pub runs: Vec<HookRun>,
}
