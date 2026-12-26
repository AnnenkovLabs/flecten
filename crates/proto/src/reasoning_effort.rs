//! How much a model thinks.

use crate::str_enum;

str_enum!(
    /// Ordered from none to max.
    ReasoningEffort {
        None = "none", Minimal = "minimal", Low = "low", Medium = "medium", High = "high",
        Xhigh = "xhigh", Max = "max",
    }
);

str_enum!(
    /// Request field that carries the thinking setting on OpenAI-compatible chat endpoints.
    ThinkingParam {
        Auto = "auto", Thinking = "thinking", EnableThinking = "enable_thinking",
        ChatTemplateKwargs = "chat_template_kwargs", Reasoning = "reasoning", None = "none",
    }
);

impl ReasoningEffort {
    /// The level with this exact wire name.
    pub fn from_name(name: &str) -> Option<ReasoningEffort> {
        Self::ALL
            .iter()
            .copied()
            .find(|effort| effort.as_str() == name)
    }
}

/// The closest supported level; on a tie the lower one, so effort never silently goes up.
pub fn nearest_reasoning_effort(
    requested: ReasoningEffort,
    supported: &[ReasoningEffort],
) -> Option<ReasoningEffort> {
    supported
        .iter()
        .copied()
        .min_by_key(|&effort| ((effort as i8 - requested as i8).abs(), effort))
}
