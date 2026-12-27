use fl_base::json::JsonObject;
use fl_proto::provider_protection::ProviderProtection;
use fl_proto::reasoning_effort::ThinkingParam;
use fl_proto::str_enum;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::*;

/// The wire protocol of a provider.
pub use fl_proto::provider_url::ProtocolHint as Protocol;

str_enum!(SignIn { Chatgpt = "chatgpt" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProtocolBaseUrls {
    #[serde(rename = "openai-chat", skip_serializing_if = "Option::is_none")]
    pub openai_chat: Option<String>,
    #[serde(rename = "openai-responses", skip_serializing_if = "Option::is_none")]
    pub openai_responses: Option<String>,
    #[serde(rename = "anthropic-messages", skip_serializing_if = "Option::is_none")]
    pub anthropic_messages: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gemini: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTransportConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retries: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TransportConfig {
    pub timeout_ms: u64,
    pub idle_timeout_ms: u64,
    pub retries: u64,
}

impl Default for TransportConfig {
    fn default() -> Self {
        TransportConfig {
            timeout_ms: 120_000,
            // A long thought or a long prompt of a local model is silent for minutes.
            idle_timeout_ms: 300_000,
            retries: 2,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelAutoRefresh {
    pub enabled: bool,
    pub overwrite_manual: bool,
}

fn auth_timeout() -> u64 {
    5000
}

fn auth_refresh() -> u64 {
    300_000
}

/// A command that prints a key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderAuth {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default = "auth_timeout")]
    pub timeout_ms: u64,
    #[serde(default = "auth_refresh")]
    pub refresh_interval_ms: u64,
}

/// One provider. `default()` is what an entry that names only protocol and address means.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProviderConfig {
    pub protocol: Protocol,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_base_urls: Option<ProtocolBaseUrls>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protection: Option<ProviderProtection>,
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignIn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport: Option<ProviderTransportConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failover_models: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub headers: IndexMap<String, String>,
    pub models: IndexMap<String, ModelConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_auto_refresh: Option<ModelAutoRefresh>,
    /// The last automatic value of each model field, so manual edits are kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_metadata_baseline: Option<IndexMap<String, ModelConfig>>,
    pub reasoning_replay: ReasoningReplay,
    pub reasoning_details: ReasoningDetails,
    pub thinking: ThinkingMode,
    pub thinking_param: ThinkingParam,
    pub thinking_keep: ThinkingKeep,
    pub clear_thinking: ClearThinking,
    pub preserve_thinking: PreserveThinking,
    pub prompt_caching: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache_ttl: Option<PromptCacheTtl>,
    pub stream_usage: bool,
    pub strict_tools: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forced_tool_choice: Option<ForcedToolChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_body: Option<JsonObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<ProviderAuth>,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        ProviderConfig {
            protocol: Protocol::OpenaiChat,
            protocol_base_urls: None,
            protection: None,
            base_url: String::new(),
            sign_in: None,
            proxy: None,
            transport_timeout_ms: None,
            transport: None,
            failover_models: None,
            api_key_env: None,
            api_key: None,
            name: None,
            headers: IndexMap::new(),
            models: IndexMap::new(),
            model_auto_refresh: None,
            model_metadata_baseline: None,
            reasoning_replay: ReasoningReplay::Auto,
            reasoning_details: ReasoningDetails::Auto,
            thinking: ThinkingMode::Auto,
            thinking_param: ThinkingParam::Auto,
            thinking_keep: ThinkingKeep::Auto,
            clear_thinking: ClearThinking::Auto,
            preserve_thinking: PreserveThinking::Auto,
            prompt_caching: true,
            prompt_cache_ttl: None,
            stream_usage: true,
            strict_tools: false,
            forced_tool_choice: None,
            parallel_tool_calls: None,
            prompt_cache_key: None,
            max_output_tokens: None,
            extra_body: None,
            auth: None,
        }
    }
}
