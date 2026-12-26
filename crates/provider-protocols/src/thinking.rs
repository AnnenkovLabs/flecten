//! How a reasoning level is written for each kind of model.

mod alibaba;
mod chat;
mod models;
mod param;

use fl_config::{ModelConfig, ReasoningMode, ThinkingMode, reasoning_levels};
use fl_events::provider::ModelRequest;
use fl_proto::reasoning_effort::{ReasoningEffort, nearest_reasoning_effort};
use fl_provider_wire::ProviderRuntime;
use serde_json::json;

use crate::fields::{JsonObject, object};
use crate::model_family::claude_version;

pub(crate) use chat::chat_thinking;

const ANTHROPIC_BUDGET_CEILING: u64 = 32_000;
const GEMINI_MAX_TOKENS: u64 = 32_768;
const MIN_BUDGET: u64 = 1024;

const fn budget_of(effort: ReasoningEffort) -> u64 {
    match effort {
        ReasoningEffort::None => 0,
        ReasoningEffort::Minimal => 1024,
        ReasoningEffort::Low => 2048,
        ReasoningEffort::Medium => 8192,
        ReasoningEffort::High => 16_384,
        ReasoningEffort::Xhigh => 24_576,
        ReasoningEffort::Max => 32_768,
    }
}

/// The levels that the settings of a model name.
pub(crate) fn own_levels(model: Option<&ModelConfig>) -> Option<&[ReasoningEffort]> {
    model?
        .reasoning_levels
        .as_deref()
        .filter(|levels| !levels.is_empty())
}

/// The closest level that the model has.
pub(crate) fn normalize_effort(
    requested: ReasoningEffort,
    model: Option<&ModelConfig>,
) -> ReasoningEffort {
    nearest(requested, model, &reasoning_levels(model))
}

/// The closest level of the model, or of `fallback` when its settings name none.
fn nearest(
    requested: ReasoningEffort,
    model: Option<&ModelConfig>,
    fallback: &[ReasoningEffort],
) -> ReasoningEffort {
    nearest_reasoning_effort(requested, own_levels(model).unwrap_or(fallback)).unwrap_or(requested)
}

pub(crate) fn cannot_reason(model: Option<&ModelConfig>) -> bool {
    model.is_some_and(|model| model.reasoning == Some(false))
}

/// What a request asks of the thinking of its model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// Nothing is sent, and the model does what it does by default.
    Default,
    Off,
    Level(ReasoningEffort),
}

impl Wanted {
    pub(crate) fn of(
        effort: Option<ReasoningEffort>,
        model: Option<&ModelConfig>,
        provider: ThinkingMode,
    ) -> Self {
        if cannot_reason(model) {
            return Wanted::Default;
        }
        match (thinking_mode(model, provider), effort) {
            (ThinkingMode::Disabled, _) | (_, Some(ReasoningEffort::None)) => Wanted::Off,
            (_, Some(effort)) => Wanted::Level(effort),
            (ThinkingMode::Enabled, None) => Wanted::Level(ReasoningEffort::Medium),
            (ThinkingMode::Auto, None) => Wanted::Default,
        }
    }
}

/// The setting of the model, else the one of the provider.
pub(crate) fn thinking_mode(model: Option<&ModelConfig>, provider: ThinkingMode) -> ThinkingMode {
    model
        .and_then(|model| model.compat.as_ref()?.thinking)
        .unwrap_or(provider)
}

/// Thinking tokens that leave room for the answer; zero when there is none.
fn budget_for(
    effort: ReasoningEffort,
    max_tokens: u64,
    configured: Option<u64>,
    ceiling: u64,
) -> u64 {
    let target = configured.unwrap_or_else(|| budget_of(effort).min(ceiling));
    if target == 0 || max_tokens <= MIN_BUDGET {
        return 0;
    }
    target.min(max_tokens - MIN_BUDGET).max(MIN_BUDGET)
}

fn has_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| text.contains(needle))
}

fn claude_at_least(model_id: &str, major: u64, minor: u64) -> bool {
    claude_version(model_id).is_some_and(|version| version.at_least(major, minor))
}

/// A MiniMax model behind the Messages API.
pub(crate) fn is_minimax(model_id: &str) -> bool {
    let id = model_id.to_lowercase();
    has_any(&id, &["minimax-m2", "minimax-m3", "minimax-m4"])
}

/// MiniMax M2, M4 and M3.1 always think and refuse a switch.
pub(crate) fn is_always_thinking_minimax(model_id: &str) -> bool {
    let id = model_id.to_lowercase();
    has_any(&id, &["minimax-m2", "minimax-m4", "minimax-m3.1"])
}

/// Whether a model behind the Messages API takes a level instead of a budget.
pub(crate) fn is_adaptive(model_id: &str, model: Option<&ModelConfig>) -> bool {
    match model.and_then(|model| model.reasoning_mode) {
        Some(ReasoningMode::Budget) => false,
        Some(ReasoningMode::Effort) => true,
        _ => is_minimax(model_id) || claude_at_least(model_id, 4, 6),
    }
}

/// The level that the Messages API accepts for `effort`; it has none below low.
pub(crate) fn anthropic_effort(
    effort: ReasoningEffort,
    model: Option<&ModelConfig>,
) -> ReasoningEffort {
    normalize_effort(effort, model).max(ReasoningEffort::Low)
}

pub(crate) fn anthropic_budget(
    effort: ReasoningEffort,
    max_tokens: u64,
    configured: Option<u64>,
) -> u64 {
    budget_for(effort, max_tokens, configured, ANTHROPIC_BUDGET_CEILING)
}

/// The `thinkingConfig` of a Gemini request, when it has one.
pub(crate) fn gemini_thinking(request: &ModelRequest, runtime: &ProviderRuntime) -> JsonObject {
    let model = runtime.model_config(&request.model);
    let level = match Wanted::of(request.reasoning, model, runtime.config.thinking) {
        Wanted::Default => return JsonObject::new(),
        Wanted::Off => None,
        Wanted::Level(effort) => Some(effort),
    };
    let has_budgets = request.model.to_lowercase().contains("gemini-2.5");
    let mode = match model.and_then(|model| model.reasoning_mode) {
        Some(mode) => mode,
        None if has_budgets => ReasoningMode::Budget,
        None => ReasoningMode::Effort,
    };
    let thoughts = level.is_some();
    let config = match (mode, level) {
        (ReasoningMode::Toggle, level) => json!({
            "includeThoughts": thoughts,
            "thinkingBudget": if level.is_some() { -1 } else { 0 },
        }),
        (ReasoningMode::Budget, level) => {
            let configured = model.and_then(|model| model.reasoning_budget);
            let budget = level.map_or(0, |effort| {
                budget_for(effort, GEMINI_MAX_TOKENS, configured, u64::MAX)
            });
            json!({ "includeThoughts": thoughts, "thinkingBudget": budget })
        }
        (_, None) => json!({ "includeThoughts": false, "thinkingLevel": "minimal" }),
        (_, Some(effort)) => {
            let level = match normalize_effort(effort, model) {
                ReasoningEffort::Max => ReasoningEffort::High,
                ReasoningEffort::None => ReasoningEffort::Minimal,
                level => level,
            };
            json!({ "includeThoughts": true, "thinkingLevel": level })
        }
    };
    object(json!({ "thinkingConfig": config }))
}
