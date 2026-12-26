//! Changing the reasoning level without rewriting the start of a request, on the vendors' own APIs.
//! <https://platform.claude.com/docs/en/build-with-claude/effort-per-message>
//! <https://developers.openai.com/api/docs/guides/reasoning.md#change-reasoning-mid-conversation>

use std::collections::HashMap;

use fl_config::{ModelConfig, Protocol, ThinkingMode};
use fl_events::message::{Message, SentEffort};
use fl_events::provider::ModelRequest;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_provider_wire::ProviderRuntime;

use crate::compat::{api_model, host_of, model_compat, variant_of};
use crate::model_family::{claude_family, gpt_major};
use crate::thinking::{cannot_reason, is_adaptive, thinking_mode};

/// The first version of each Claude family that accepts a level per message.
const CLAUDE_FROM: [(&str, u64, u64); 5] = [
    ("opus", 5, 0),
    ("sonnet", 5, 5),
    ("haiku", 5, 5),
    ("fable", 5, 1),
    ("mythos", 5, 1),
];

/// The level that a vendor documents for a request that names none. Other models stay unknown.
pub(crate) fn default_effort(model_id: &str) -> Option<ReasoningEffort> {
    match model_id {
        "claude-fable-5-1" | "claude-fable-5-2" | "claude-mythos-5-1" | "claude-mythos-5-2"
        | "claude-opus-5" | "claude-sonnet-5-5" => Some(ReasoningEffort::High),
        "claude-opus-5-5" | "claude-opus-5-6" | "claude-sonnet-5-6" | "claude-haiku-5-5"
        | "gpt-6-sol" | "gpt-6-luna" | "gpt-6.1-sol" | "gpt-6.3-astra" => {
            Some(ReasoningEffort::Medium)
        }
        _ => None,
    }
}

/// A model at one address, as far as its reasoning level matters.
#[derive(Debug, Clone, Copy)]
pub struct EffortEndpoint<'a> {
    pub protocol: Protocol,
    pub base_url: &'a str,
    /// The id the API receives.
    pub model_id: &'a str,
    pub model: Option<&'a ModelConfig>,
    /// The setting of the provider.
    pub thinking: ThinkingMode,
}

/// Whether a new level keeps the prompt cache. Requests and the model picker both ask this.
pub fn keeps_cache_on_effort_change(target: &EffortEndpoint<'_>) -> bool {
    let EffortEndpoint {
        model_id, model, ..
    } = *target;
    if cannot_reason(model) || thinking_mode(model, target.thinking) == ThinkingMode::Disabled {
        return false;
    }
    let is_host = |host: &str| host_of(target.base_url).as_deref() == Some(host);
    match target.protocol {
        Protocol::OpenaiResponses => model_compat(model, |compat| compat.effort_updates)
            .unwrap_or_else(|| is_host("api.openai.com") && gpt_major(model_id) >= Some(6)),
        Protocol::AnthropicMessages => {
            let accepts = claude_family(model_id).is_some_and(|(family, version)| {
                CLAUDE_FROM.iter().any(|(known, major, minor)| {
                    *known == family && version.at_least(*major, *minor)
                })
            });
            accepts && is_host("api.anthropic.com") && is_adaptive(model_id, model)
        }
        Protocol::OpenaiChat | Protocol::Gemini => false,
    }
}

/// The level a message was sent with; nothing for `auto`.
fn level(sent: SentEffort) -> Option<ReasoningEffort> {
    ReasoningEffort::from_name(sent.as_str())
}

/// How a chat with several levels is sent.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct EffortPlan {
    /// Goes into the field of the request, the same for as long as the first message is kept.
    pub base: Option<ReasoningEffort>,
    /// The new level right before the message with this number.
    pub updates: HashMap<usize, ReasoningEffort>,
}

/// Derived from the history alone, so every request repeats the earlier bytes. `sent_level` is the
/// level the vendor would run at; nothing when it cannot be written as a change per message.
/// Without a plan the request is sent the plain way.
pub(crate) fn effort_plan(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
    sent_level: impl Fn(Option<ReasoningEffort>) -> Option<ReasoningEffort>,
) -> Option<EffortPlan> {
    let model = runtime.model_config(&request.model);
    let is_supported = keeps_cache_on_effort_change(&EffortEndpoint {
        protocol: runtime.protocol,
        base_url: &runtime.base_url,
        model_id: api_model(request),
        model,
        thinking: runtime.config.thinking,
    });
    // A variant that fixes its own level overrides what the messages recorded.
    let fixed = variant_of(model, request).and_then(|variant| variant.reasoning);
    if !is_supported || fixed.is_some() {
        return None;
    }
    let mut records = request
        .messages
        .iter()
        .enumerate()
        .filter_map(|(at, message)| match message {
            Message::User(user) => Some((at, user.effort?)),
            _ => None,
        })
        .filter(|(_, sent)| *sent == SentEffort::Auto || sent_level(level(*sent)).is_some())
        .map(|(at, sent)| (at, level(sent)));
    let (_, base) = records.next()?;
    let mut current = sent_level(base);
    let mut last = base;
    let mut updates = HashMap::new();
    for (at, chosen) in records {
        last = chosen;
        let Some(next) = sent_level(chosen).filter(|next| current != Some(*next)) else {
            continue;
        };
        updates.insert(at, next);
        current = Some(next);
    }
    // Back to "auto" on a model with no documented default: only the plain request can say that.
    if current.is_some() && sent_level(last).is_none() {
        return None;
    }
    Some(EffortPlan { base, updates })
}
