//! Whether a role's model choice is usable with the configured providers.

use fl_proto::model_choice::ModelChoice;
use indexmap::IndexMap;

use crate::schema::{HarnessConfig, ProviderConfig};

/// The settings of a chat with a model of its own. A choice without a level or a variant clears it.
pub fn with_model_choice(config: &HarnessConfig, choice: &ModelChoice) -> HarnessConfig {
    HarnessConfig {
        provider: choice.provider.clone(),
        model: choice.model.clone(),
        reasoning: choice.reasoning,
        variant: choice.variant.clone(),
        ..config.clone()
    }
}

/// Why the choice cannot be used, if it cannot.
pub fn model_choice_error(
    providers: &IndexMap<String, ProviderConfig>,
    choice: &ModelChoice,
) -> Option<String> {
    let ModelChoice {
        provider,
        model: id,
        variant,
        ..
    } = choice;
    let Some(definition) = providers.get(provider) else {
        return Some(format!("unknown provider: {provider}"));
    };
    let model = definition.models.get(id);
    if model.is_none() && !definition.models.is_empty() {
        return Some(format!("unknown model for {provider}: {id}"));
    }
    if model.is_some_and(|m| m.disabled == Some(true)) {
        return Some(format!("Model is disabled: {id}"));
    }
    if model.is_some_and(|m| m.tools == Some(false)) {
        return Some(format!("Model requires tool calling support: {id}"));
    }
    let variant = variant.as_ref()?;
    let variants = model.and_then(|m| m.variants.as_ref());
    let known = variants.is_some_and(|v| v.contains_key(variant));
    (!known).then(|| format!("Unknown model variant: {variant}"))
}
