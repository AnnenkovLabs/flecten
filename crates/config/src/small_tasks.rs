//! Which model does the small background tasks.

use fl_proto::reasoning_effort::ReasoningEffort;

use crate::HarnessConfig;

/// The model that does the small tasks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallTasksTarget {
    pub provider: String,
    pub model: String,
    pub reasoning: ReasoningEffort,
    pub variant: Option<String>,
}

/// The configured small-tasks model; nothing when none is set or it cannot be used.
pub fn small_tasks_target(config: &HarnessConfig) -> Option<SmallTasksTarget> {
    let selected = config.small_tasks.as_ref()?;
    choice_target(
        config,
        &selected.provider,
        &selected.model,
        selected.reasoning,
        selected.variant.as_deref(),
    )
}

/// A chosen model when it can be used; an empty provider is the one of the chats.
pub fn choice_target(
    config: &HarnessConfig,
    provider: &str,
    model: &str,
    reasoning: Option<ReasoningEffort>,
    variant: Option<&str>,
) -> Option<SmallTasksTarget> {
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    let provider = match provider.trim() {
        "" => config.provider.as_str(),
        provider => provider,
    };
    let definition = config.providers.get(provider)?;
    let found = definition.models.get(model);
    if !definition.models.is_empty() && found.is_none() {
        return None;
    }
    if found.is_some_and(|model| model.disabled == Some(true)) {
        return None;
    }
    let variant = variant.filter(|variant| !variant.is_empty());
    if let Some(variant) = variant {
        found?.variants.as_ref()?.get(variant)?;
    }
    Some(SmallTasksTarget {
        provider: provider.to_owned(),
        model: model.to_owned(),
        reasoning: reasoning.unwrap_or(ReasoningEffort::None),
        variant: variant.map(str::to_owned),
    })
}
