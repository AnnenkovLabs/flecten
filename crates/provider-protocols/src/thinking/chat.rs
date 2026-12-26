//! The dialects in which OpenAI-compatible chat endpoints take a reasoning level.

use fl_config::{
    ClearThinking, ModelCompat, ModelConfig, PreserveThinking, ReasoningMode, ThinkingKeep,
};
use fl_proto::reasoning_effort::{ReasoningEffort, ThinkingParam};
use fl_provider_wire::ProviderRuntime;
use serde_json::{Value, json};

use super::models::{is_alibaba_with_levels, is_deepseek_with_levels, version_after};
use super::param::{is_provider, thinking_param};
use super::{Wanted, budget_for, has_any, nearest, normalize_effort, own_levels};
use crate::compat::is_open_router;
use crate::fields::{JsonObject, object};

const LOW_HIGH_MAX: [ReasoningEffort; 3] = [
    ReasoningEffort::Low,
    ReasoningEffort::High,
    ReasoningEffort::Max,
];
pub(super) const HIGH_MAX: [ReasoningEffort; 2] = [ReasoningEffort::High, ReasoningEffort::Max];
pub(super) const LOW_MEDIUM_XHIGH: [ReasoningEffort; 3] = [
    ReasoningEffort::Low,
    ReasoningEffort::Medium,
    ReasoningEffort::Xhigh,
];
const LOW_HIGH_XHIGH: [ReasoningEffort; 3] = [
    ReasoningEffort::Low,
    ReasoningEffort::High,
    ReasoningEffort::Xhigh,
];

/// One request to a chat endpoint, as far as its thinking goes.
pub(super) struct Dialect<'a> {
    runtime: &'a ProviderRuntime,
    pub model: Option<&'a ModelConfig>,
    /// The id the API receives, in lower case.
    pub id: String,
    pub max_tokens: u64,
    /// Nothing turns the thinking off.
    pub level: Option<ReasoningEffort>,
}

/// The reasoning fields of a chat request.
pub(crate) fn chat_thinking(
    runtime: &ProviderRuntime,
    model: Option<&ModelConfig>,
    api_model: &str,
    effort: Option<ReasoningEffort>,
    max_tokens: u64,
) -> JsonObject {
    let level = match Wanted::of(effort, model, runtime.config.thinking) {
        Wanted::Default => return JsonObject::new(),
        Wanted::Off => None,
        Wanted::Level(effort) => Some(effort),
    };
    let dialect = Dialect {
        runtime,
        model,
        id: api_model.to_lowercase(),
        max_tokens,
        level,
    };
    if is_open_router(runtime) {
        return object(dialect.open_router());
    }
    let own = dialect.compat(|compat| compat.thinking_param);
    let canonical = model.and_then(|model| model.canonical_id.as_deref());
    let param = own
        .filter(|param| *param != ThinkingParam::Auto)
        .unwrap_or_else(|| thinking_param(runtime, canonical.unwrap_or(api_model)));
    object(match param {
        ThinkingParam::EnableThinking => dialect.enable_thinking(),
        ThinkingParam::Thinking => dialect.thinking(),
        ThinkingParam::ChatTemplateKwargs => match dialect.template_kwargs() {
            Some(kwargs) => json!({ "chat_template_kwargs": kwargs }),
            None => json!({}),
        },
        ThinkingParam::Reasoning => match dialect.plain_effort() {
            Some(effort) => json!({ "reasoning": { "effort": effort } }),
            None => json!({}),
        },
        ThinkingParam::Auto | ThinkingParam::None => match dialect.plain_effort() {
            Some(effort) => json!({ "reasoning_effort": effort }),
            None => json!({}),
        },
    })
}

impl Dialect<'_> {
    fn compat<T>(&self, read: impl FnOnce(&ModelCompat) -> Option<T>) -> Option<T> {
        read(self.model?.compat.as_ref()?)
    }

    pub(super) fn mode(&self) -> Option<ReasoningMode> {
        self.model?.reasoning_mode
    }

    fn has_effort_mode(&self) -> bool {
        self.mode() == Some(ReasoningMode::Effort)
    }

    pub(super) fn has_levels(&self) -> bool {
        own_levels(self.model).is_some()
    }

    pub(super) fn nearest(
        &self,
        level: ReasoningEffort,
        fallback: &[ReasoningEffort],
    ) -> ReasoningEffort {
        nearest(level, self.model, fallback)
    }

    pub(super) fn preserves_qwen(&self) -> bool {
        let own = self.compat(|compat| compat.preserve_thinking);
        match own.unwrap_or(self.runtime.config.preserve_thinking) {
            PreserveThinking::On => true,
            PreserveThinking::Auto => self.runtime.provider_id == "alibaba",
            PreserveThinking::Off => false,
        }
    }

    fn keeps_zai_thinking(&self) -> bool {
        let own = self.compat(|compat| compat.clear_thinking);
        match own.unwrap_or(self.runtime.config.clear_thinking) {
            ClearThinking::Keep => true,
            ClearThinking::Auto => is_provider(self.runtime, "zai", "api.z.ai"),
            ClearThinking::Clear => false,
        }
    }

    fn keeps_moonshot_thinking(&self) -> bool {
        let own = self.compat(|compat| compat.thinking_keep);
        match own.unwrap_or(self.runtime.config.thinking_keep) {
            ThinkingKeep::All => true,
            ThinkingKeep::Auto => is_provider(self.runtime, "moonshotai", "moonshot."),
            ThinkingKeep::None => false,
        }
    }

    /// The effort of endpoints without a dialect of their own.
    fn plain_effort(&self) -> Option<ReasoningEffort> {
        let Some(level) = self.level else {
            let has_none = own_levels(self.model)?.contains(&ReasoningEffort::None);
            return has_none.then_some(ReasoningEffort::None);
        };
        (self.mode() != Some(ReasoningMode::Toggle)).then(|| normalize_effort(level, self.model))
    }

    fn open_router(&self) -> Value {
        let Some(level) = self.level else {
            return json!({ "reasoning": { "enabled": false } });
        };
        match self.mode() {
            Some(ReasoningMode::Toggle) => json!({ "reasoning": { "enabled": true } }),
            Some(ReasoningMode::Budget) => {
                let configured = self.model.and_then(|model| model.reasoning_budget);
                match budget_for(level, self.max_tokens, configured, u64::MAX) {
                    0 => json!({}),
                    budget => json!({ "reasoning": { "max_tokens": budget } }),
                }
            }
            _ => json!({ "reasoning": { "effort": normalize_effort(level, self.model) } }),
        }
    }

    /// Thinking switched on, with what the vendor needs to keep the earlier thinking.
    fn enabled(&self, moonshot: bool, zai: bool) -> JsonObject {
        let mut thinking = object(json!({ "type": "enabled" }));
        if moonshot && self.keeps_moonshot_thinking() {
            thinking.insert("keep".into(), "all".into());
        }
        if zai && self.keeps_zai_thinking() {
            thinking.insert("clear_thinking".into(), false.into());
        }
        thinking
    }

    /// DeepSeek, Moonshot and Zhipu.
    fn thinking(&self) -> Value {
        let id = self.id.as_str();
        if has_any(id, &["kimi-k3", "kimi.k3"]) {
            return json!({ "reasoning_effort": self.kimi_k3_effort() });
        }
        if has_any(
            id,
            &["kimi-k2-thinking", "kimi-k2.7-code", "kimi-k2-7-code"],
        ) {
            return json!({ "thinking": self.enabled(true, false) });
        }
        let glm = version_after(id, "glm");
        if glm >= Some((5, 3)) {
            let level = self.level.unwrap_or(ReasoningEffort::Low);
            let effort = self.nearest(level, &LOW_HIGH_MAX);
            return json!({ "thinking": self.enabled(false, true), "reasoning_effort": effort });
        }
        let Some(level) = self.level else {
            return json!({ "thinking": { "type": "disabled" } });
        };
        let thinking = self.enabled(true, true);
        let effort = if glm == Some((5, 2)) {
            self.nearest(level, &HIGH_MAX)
        } else if is_deepseek_with_levels(id) {
            self.nearest(level, &LOW_HIGH_MAX)
        } else if self.has_effort_mode() || self.has_levels() {
            normalize_effort(level, self.model)
        } else {
            return json!({ "thinking": thinking });
        };
        json!({ "thinking": thinking, "reasoning_effort": effort })
    }

    fn kimi_k3_effort(&self) -> ReasoningEffort {
        let level = self.level.unwrap_or(ReasoningEffort::Low);
        if self.has_levels() {
            return normalize_effort(level, self.model);
        }
        match level {
            ReasoningEffort::None | ReasoningEffort::Minimal | ReasoningEffort::Low => {
                ReasoningEffort::Low
            }
            ReasoningEffort::Medium | ReasoningEffort::High => ReasoningEffort::High,
            ReasoningEffort::Xhigh | ReasoningEffort::Max => ReasoningEffort::Max,
        }
    }

    /// NVIDIA passes the switches of each model's own chat template.
    fn template_kwargs(&self) -> Option<JsonObject> {
        let id = self.id.as_str();
        if has_any(id, &["minimax-m3", "minimax.m3"]) {
            let mode = if self.level.is_some() {
                "enabled"
            } else {
                "disabled"
            };
            return Some(object(json!({ "thinking_mode": mode })));
        }
        if has_any(id, &["deepseek", "kimi-k2.6", "kimi-k2-6"]) {
            let mut kwargs = object(json!({ "thinking": self.level.is_some() }));
            let has_levels = is_deepseek_with_levels(id) || self.has_effort_mode();
            if let Some(level) = self.level.filter(|_| has_levels) {
                let effort = self.nearest(level, &LOW_HIGH_MAX);
                kwargs.insert("reasoning_effort".into(), json!(effort));
            }
            return Some(kwargs);
        }
        let mut kwargs = object(json!({ "enable_thinking": self.level.is_some() }));
        let Some(level) = self.level else {
            return Some(kwargs);
        };
        if id.contains("glm") {
            kwargs.insert("clear_thinking".into(), false.into());
            return Some(kwargs);
        }
        if self.preserves_qwen() {
            kwargs.insert("preserve_thinking".into(), true.into());
        }
        if is_alibaba_with_levels(id) || self.has_effort_mode() {
            let is_qwen4 = version_after(id, "qwen") >= Some((4, 0));
            let fallback = if is_qwen4 {
                LOW_HIGH_XHIGH
            } else {
                LOW_MEDIUM_XHIGH
            };
            kwargs.insert(
                "reasoning_effort".into(),
                json!(self.nearest(level, &fallback)),
            );
        }
        Some(kwargs)
    }
}
