use fl_base::json::{JsonObject, js_f64, js_f64_opt};
use fl_proto::reasoning_effort::{ReasoningEffort, ThinkingParam};
use fl_proto::str_enum;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::Protocol;

str_enum!(ReasoningMode { Effort = "effort", Budget = "budget", Toggle = "toggle", None = "none" });
str_enum!(ReasoningReplay { Auto = "auto", Always = "always", Never = "never", Alias = "alias" });
str_enum!(ReasoningDetails { Auto = "auto", Always = "always", Never = "never" });
str_enum!(ThinkingMode { Auto = "auto", Enabled = "enabled", Disabled = "disabled" });
str_enum!(ThinkingKeep { Auto = "auto", All = "all", None = "none" });
str_enum!(
    /// How a Claude Messages request turns thinking off; "unavailable" means the model always thinks.
    ThinkingOff { Disabled = "disabled", BetweenTools = "between_tools", Unavailable = "unavailable" }
);
str_enum!(ClearThinking { Auto = "auto", Keep = "keep", Clear = "clear" });
str_enum!(PreserveThinking { Auto = "auto", On = "on", Off = "off" });
str_enum!(PromptCacheTtl { FiveMinutes = "5m", OneHour = "1h" });
str_enum!(
    /// When a forced tool call is accepted: always, only with thinking off, or never.
    ForcedToolChoice { Always = "always", ThinkingOff = "thinking_off", Never = "never" }
);
str_enum!(MaxTokensParameter {
    Auto = "auto", MaxTokens = "max_tokens", MaxCompletionTokens = "max_completion_tokens",
});

/// Per-model overrides of the provider's request behaviour.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelCompat {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_replay: Option<ReasoningReplay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_details: Option<ReasoningDetails>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_param: Option<ThinkingParam>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_keep: Option<ThinkingKeep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_off: Option<ThinkingOff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clear_thinking: Option<ClearThinking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preserve_thinking: Option<PreserveThinking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_caching: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache_ttl: Option<PromptCacheTtl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defer_tools: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_usage: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strict_tools: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forced_tool_choice: Option<ForcedToolChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort_updates: Option<bool>,
    /// The server leaves the reasoning in the answer, between `<think>` and `</think>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub think_tags: Option<bool>,
}

/// Prices in USD per million tokens.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCost {
    #[serde(serialize_with = "js_f64")]
    pub input: f64,
    #[serde(serialize_with = "js_f64")]
    pub output: f64,
    #[serde(
        default,
        serialize_with = "js_f64_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache_read: Option<f64>,
    #[serde(
        default,
        serialize_with = "js_f64_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache_write: Option<f64>,
    /// Dearer prices for long requests.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tiers: Vec<CostTier>,
}

/// The prices of a request whose input is longer than `above` tokens, in place of the others.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostTier {
    pub above: u64,
    #[serde(serialize_with = "js_f64")]
    pub input: f64,
    #[serde(serialize_with = "js_f64")]
    pub output: f64,
    #[serde(
        default,
        serialize_with = "js_f64_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache_read: Option<f64>,
    #[serde(
        default,
        serialize_with = "js_f64_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache_write: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelVariant {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    #[serde(serialize_with = "js_f64_opt", skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<ModelCost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<JsonObject>,
}

fn output_name() -> String {
    "output".to_owned()
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuredOutputFormat {
    #[serde(default = "output_name")]
    pub name: String,
    pub schema: JsonObject,
    #[serde(default = "yes")]
    pub strict: bool,
}

/// Whether a model answers in a schema, or the schema it must answer in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StructuredOutput {
    Supported(bool),
    Format(StructuredOutputFormat),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Modalities {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Verified {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// What is known about one model; every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<Protocol>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_mode: Option<ReasoningMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_levels: Option<Vec<ReasoningEffort>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_budget: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_toggle: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structured_output: Option<StructuredOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computer_use: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interleaved_reasoning: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens_parameter: Option<MaxTokensParameter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failover_models: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_body: Option<JsonObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<ModelCost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub knowledge: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_weights: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical_id: Option<String>,
    /// Set when this id is one reasoning level of that base model; derived on load.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modalities: Option<Modalities>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variants: Option<IndexMap<String, ModelVariant>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compat: Option<ModelCompat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified: Option<Verified>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}
