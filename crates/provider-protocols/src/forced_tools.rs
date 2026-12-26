//! Documented limits on forced tool calls, and the tool choice that each request can send.

use fl_config::{ForcedToolChoice, ModelConfig, Protocol, ThinkingMode, ThinkingOff};
use fl_events::provider::{ModelRequest, ToolChoice};
use fl_proto::model_identity::{model_leaf, version_order_key};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_provider_wire::ProviderRuntime;

use crate::compat::{api_model, host_of, model_compat};
use crate::fields::{JsonObject, child, has_type};
use crate::thinking::{cannot_reason, thinking_mode};

/// The first version of each Claude family that answers 400 to `any` and `tool`; later ones do too.
/// <https://platform.claude.com/docs/en/agents-and-tools/tool-use/define-tools#forcing-tool-use>
/// <https://platform.claude.com/docs/en/build-with-claude/thinking/reference/configuration>
// ponytail: read from the API id, the canonical id, then the key in the settings. An id of a
// platform that none resolves, or a new family, needs compat.forcedToolChoice in the settings of
// the model until a catalog publishes this limit.
fn unforced_from(tier: &str) -> Option<(u64, u64)> {
    match tier {
        "opus" | "sonnet" => Some((5, 5)),
        "fable" | "mythos" => Some((5, 1)),
        _ => None,
    }
}

fn claude_limits(id: &str) -> Option<ThinkingOff> {
    let key = version_order_key(&model_leaf(id))?;
    let parts: Vec<&str> = key.split('/').collect();
    // A qualifier after the tier names a derivative, which does not inherit the limits.
    let ["claude", major, minor, tier] = parts[..] else {
        return None;
    };
    let version = (major.parse().unwrap_or(0), minor.parse().unwrap_or(0));
    if version < unforced_from(tier)? {
        return None;
    }
    // Only Claude Sonnet 5.5 has a switch; the others always think.
    let has_switch = tier == "sonnet" && version == (5, 5);
    Some(if has_switch {
        ThinkingOff::BetweenTools
    } else {
        ThinkingOff::Unavailable
    })
}

/// How a Claude model that cannot be forced to call a tool switches its thinking off. Nothing for
/// every other model.
pub(crate) fn documented_claude(
    request: &ModelRequest,
    model: Option<&ModelConfig>,
) -> Option<ThinkingOff> {
    let canonical = model.and_then(|model| model.canonical_id.as_deref());
    [Some(api_model(request)), canonical, Some(&request.model)]
        .into_iter()
        .flatten()
        .find_map(claude_limits)
}

/// The limits of a vendor's own API. Other hosts of the same models are not assumed.
fn domain_limit(domain: &str, protocol: Protocol, model: &str) -> Option<ForcedToolChoice> {
    use ForcedToolChoice::{Never, ThinkingOff};
    Some(match (domain, protocol) {
        // https://api-docs.deepseek.com/api/create-chat-completion, /guides/anthropic_api
        ("api.deepseek.com", Protocol::OpenaiChat | Protocol::AnthropicMessages) => ThinkingOff,
        // https://docs.z.ai/api-reference/llm/chat-completion
        ("api.z.ai" | "open.bigmodel.cn", Protocol::OpenaiChat) => Never,
        // https://platform.minimax.io/docs/api-reference/text-anthropic-api
        (
            "api.minimax.io" | "api.minimax.cn",
            Protocol::AnthropicMessages | Protocol::OpenaiResponses,
        ) => Never,
        // https://platform.kimi.ai/docs/api/models-overview
        ("api.moonshot.ai" | "api.moonshot.cn", _)
            if ["kimi-k2.6", "kimi-k2.7-code", "kimi-k2.7-code-highspeed"].contains(&model) =>
        {
            Never
        }
        // https://www.alibabacloud.com/help/en/model-studio/qwen-function-calling
        ("aliyuncs.com", Protocol::OpenaiChat) => ThinkingOff,
        _ => return None,
    })
}

/// The limit of the host or of its closest listed parent domain.
fn endpoint_limit(runtime: &ProviderRuntime, request: &ModelRequest) -> Option<ForcedToolChoice> {
    let host = host_of(&runtime.base_url)?;
    let model = api_model(request).to_lowercase();
    let mut domain = host.as_str();
    loop {
        if let Some(limit) = domain_limit(domain, runtime.protocol, &model) {
            return Some(limit);
        }
        domain = domain.split_once('.')?.1;
    }
}

fn forced_tool_support(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
    model: Option<&ModelConfig>,
) -> ForcedToolChoice {
    let documented = || documented_claude(request, model).map(|_| ForcedToolChoice::Never);
    model_compat(model, |compat| compat.forced_tool_choice)
        .or(runtime.config.forced_tool_choice)
        .or_else(documented)
        .or_else(|| endpoint_limit(runtime, request))
        .unwrap_or(ForcedToolChoice::Always)
}

/// The tool choice that goes out, and the answer limit that fits it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResolvedToolChoice {
    pub tool_choice: Option<ToolChoice>,
    pub max_tokens: u64,
}

/// The tool choice this model accepts. A call that cannot be forced is asked for with `Auto`, and
/// the caller still checks for it, so a missing call stays an error there. `thinking` holds the
/// reasoning fields of the same body.
pub(crate) fn resolve_tool_choice(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
    thinking: &JsonObject,
) -> ResolvedToolChoice {
    let plain = ResolvedToolChoice {
        tool_choice: request.tool_choice.filter(|_| !request.tools.is_empty()),
        max_tokens: request.max_tokens,
    };
    if plain.tool_choice != Some(ToolChoice::Required) {
        return plain;
    }
    let model = runtime.model_config(&request.model);
    let is_switched_off = thinking_mode(model, runtime.config.thinking) == ThinkingMode::Disabled
        || request.reasoning == Some(ReasoningEffort::None);
    // A model without a documented switch gets no fields and may still think by default.
    let is_off = cannot_reason(model) || is_switched_off && !thinking.is_empty();
    let has_manual_thinking = runtime.protocol == Protocol::AnthropicMessages
        && child(thinking, "thinking").is_some_and(|thinking| has_type(thinking, "enabled"));
    let can_force = match forced_tool_support(request, runtime, model) {
        ForcedToolChoice::Always => true,
        ForcedToolChoice::ThinkingOff => is_off,
        ForcedToolChoice::Never => false,
    };
    if can_force && !has_manual_thinking {
        return plain;
    }
    ResolvedToolChoice {
        tool_choice: Some(ToolChoice::Auto),
        max_tokens: request.unforced_max_tokens.unwrap_or(request.max_tokens),
    }
}
