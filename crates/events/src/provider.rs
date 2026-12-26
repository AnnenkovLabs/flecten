//! What goes to a model provider and what comes back, in the words of the core.

use std::collections::BTreeMap;
use std::sync::Arc;

use fl_base::json::{JsonObject, SharedObject, js_f64, js_f64_opt};
use fl_proto::check::{opt_len, range, some};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::message::Message;
use crate::number::count;
use crate::shared;
use crate::usage::Usage;

str_enum!(ResponseStatus { Complete = "complete", Failed = "failed" });
str_enum!(ReportedUsage { Reported = "reported", Missing = "missing" });
str_enum!(StopReason { End = "end", ToolUse = "tool_use", MaxTokens = "max_tokens" });
str_enum!(
    /// `Required` is sent as `Auto` where the model cannot be forced, so a call can be missing.
    ToolChoice { Auto = "auto", Required = "required", None = "none" }
);
str_enum!(
    /// Set on requests that serve the harness, not the task.
    RequestPurpose { Progress = "progress" }
);

/// Operational evidence only. Provider content and request headers never enter this record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderResponse {
    pub protocol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested: Option<bool>,
    pub status: ResponseStatus,
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_finish_reason: Option<String>,
    #[serde(deserialize_with = "count")]
    pub frames: u64,
    #[serde(deserialize_with = "count")]
    pub invalid_frames: u64,
    #[serde(deserialize_with = "count")]
    pub unsupported_frames: u64,
    #[serde(deserialize_with = "count")]
    pub text_bytes: u64,
    #[serde(deserialize_with = "count")]
    pub reasoning_bytes: u64,
    #[serde(deserialize_with = "count")]
    pub tool_calls: u64,
    pub usage: ReportedUsage,
    pub terminal: bool,
    #[serde(serialize_with = "js_f64")]
    pub duration_ms: f64,
}

impl Validate for ProviderResponse {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.request_id, 0, 256, path, "requestId")?;
        opt_len(
            &self.original_finish_reason,
            0,
            128,
            path,
            "originalFinishReason",
        )?;
        range(self.duration_ms, 0.0, f64::MAX, path, "durationMs")
    }
}

parsed!(ProviderResponse);

/// The evidence a failed request left: a provider error keeps it under `response` in its data.
pub fn response_of_error(error: &fl_base::Error) -> Option<ProviderResponse> {
    ProviderResponse::parse(error.data()?.get("response")?.clone()).ok()
}

/// A tool as the provider announces it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSchema {
    pub name: String,
    pub description: String,
    /// JSON schema with an object at its root.
    pub parameters: SharedObject,
    /// Native deferred loading, which keeps the cached prefix of static tools.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defer_loading: Option<bool>,
}

/// A JSON schema the whole answer must follow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuredOutputFormat {
    #[serde(default = "output_name")]
    pub name: String,
    pub schema: JsonObject,
    #[serde(default = "strict")]
    pub strict: bool,
}

fn output_name() -> String {
    "output".to_owned()
}

fn strict() -> bool {
    true
}

/// One request to a model. Cloning it shares the history and the tools.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<RequestPurpose>,
    pub model: String,
    pub system: String,
    /// Dynamic system suffix kept outside the static prompt cache breakpoint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_dynamic: Option<String>,
    #[serde(with = "shared")]
    pub messages: Arc<Vec<Message>>,
    #[serde(with = "shared")]
    pub tools: Arc<Vec<ToolSchema>>,
    /// Every tool that waits behind `tool_search`, loaded or not; loaded ones are in `tools` too.
    /// Only protocols that load tools by reference send it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deferred_tools: Option<Vec<ToolSchema>>,
    pub max_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "js_f64_opt")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    /// Output limit for an `Auto` sent instead of `Required`, where the model can think before its
    /// tool call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unforced_max_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<StructuredOutputFormat>,
    /// Maps tool names the model may emit to the canonical names in `tools`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_aliases: Option<BTreeMap<String, String>>,
}

/// A piece of the answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ModelEvent {
    Response {
        response: Box<ProviderResponse>,
    },
    Text {
        delta: String,
    },
    Reasoning {
        delta: String,
    },
    ToolCall {
        id: String,
        name: String,
        args: Value,
        #[serde(
            default,
            deserialize_with = "some",
            skip_serializing_if = "Option::is_none"
        )]
        extra_content: Option<Value>,
    },
    ProviderData {
        data: Value,
    },
    ToolCallProgress {
        index: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        delta: Option<String>,
    },
    Usage {
        #[serde(skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        attempt_id: Option<String>,
        #[serde(flatten)]
        usage: Usage,
    },
    /// Failover moved the request to a fallback model; it comes right before that model's output.
    Route {
        provider: String,
        model: String,
        reason: String,
    },
    Done {
        reason: StopReason,
        #[serde(skip_serializing_if = "Option::is_none")]
        response: Option<Box<ProviderResponse>>,
    },
}
