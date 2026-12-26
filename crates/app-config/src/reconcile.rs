use fl_config::{HarnessConfig, ModelConfig};
use fl_proto::model_choice::ModelChoice;
use indexmap::IndexMap;

type Models = IndexMap<String, ModelConfig>;

/// The first enabled model of a provider, else any.
pub fn pick_fallback_model(models: &Models) -> Option<&str> {
    let enabled = models
        .iter()
        .find(|(_, model)| model.disabled != Some(true));
    enabled
        .or_else(|| models.first())
        .map(|(id, _)| id.as_str())
}

fn has_variant(models: &Models, model: &str, variant: &str) -> bool {
    let entry = models.get(model).and_then(|m| m.variants.as_ref());
    entry.is_some_and(|variants| variants.contains_key(variant))
}

fn gone(name: &str, model: &str, outcome: &str) -> String {
    format!("{name} model \"{model}\" is no longer returned by the provider and {outcome}.")
}

/// Keeps a saved choice of this provider only while its model exists.
fn keep(choice: &mut ModelChoice, models: &Models) -> bool {
    if !models.contains_key(&choice.model) {
        return false;
    }
    if choice
        .variant
        .as_ref()
        .is_some_and(|v| !has_variant(models, &choice.model, v))
    {
        choice.variant = None;
    }
    true
}

fn optional(
    slot: &mut Option<ModelChoice>,
    id: &str,
    models: &Models,
    name: &str,
    out: &mut Vec<String>,
) {
    let Some(choice) = slot.as_mut().filter(|choice| choice.provider == id) else {
        return;
    };
    if !keep(choice, models) {
        out.push(gone(name, &choice.model, "was cleared"));
        *slot = None;
    }
}

/// Repairs every saved reference to a model the provider no longer has, and says what changed.
pub fn reconcile_provider_models(config: &mut HarnessConfig, provider_id: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    let Some(provider) = config.providers.get(provider_id) else {
        return warnings;
    };
    let models = &provider.models;
    if config.provider == provider_id {
        if !models.contains_key(&config.model) {
            if let Some(fallback) = pick_fallback_model(models) {
                warnings.push(format!(
                    "Active model \"{}\" is no longer returned by the provider and was removed. Switched to \"{fallback}\".",
                    config.model
                ));
                config.model = fallback.to_owned();
                config.variant = None;
            }
        } else if config
            .variant
            .as_ref()
            .is_some_and(|v| !has_variant(models, &config.model, v))
        {
            config.variant = None;
        }
    }
    let conversation = &mut config.conversation;
    optional(
        &mut conversation.talker,
        provider_id,
        models,
        "Talker",
        &mut warnings,
    );
    optional(
        &mut conversation.worker,
        provider_id,
        models,
        "Worker",
        &mut warnings,
    );
    if let Some(subagents) = &mut config.subagents.models {
        subagents.retain(|role, choice| {
            let kept = choice.provider != provider_id || keep(choice, models);
            if !kept {
                warnings.push(format!(
                    "Subagent \"{role}\" model \"{}\" is no longer returned by the provider and was cleared.",
                    choice.model
                ));
            }
            kept
        });
    }
    if let Some(twin) = &mut config.twin {
        optional(&mut twin.model, provider_id, models, "Twin", &mut warnings);
    }
    let active = config.provider.as_str();
    for (side, name) in [
        (&mut config.vision, "Vision"),
        (&mut config.small_tasks, "Small tasks"),
    ] {
        let Some(side) = side else { continue };
        let owner = if side.provider.is_empty() {
            active
        } else {
            &side.provider
        };
        if side.model.is_empty() || owner != provider_id {
            continue;
        }
        if !models.contains_key(&side.model) {
            warnings.push(gone(name, &side.model, "was cleared"));
            side.model.clear();
            side.variant = None;
        } else if side
            .variant
            .as_ref()
            .is_some_and(|v| !has_variant(models, &side.model, v))
        {
            side.variant = None;
        }
    }
    if let Some(translation) = &mut config.translation
        && translation.provider == provider_id
        && !translation.model.is_empty()
        && !models.contains_key(&translation.model)
    {
        warnings.push(gone("Translation", &translation.model, "was disabled"));
        translation.enabled = false;
        translation.model.clear();
    }
    let failover = &mut config.failover;
    if !failover.providers.is_empty() {
        failover
            .providers
            .retain(|entry| entry.provider != provider_id || models.contains_key(&entry.model));
        if failover.providers.is_empty() {
            failover.enabled = false;
        }
    }
    warnings
}
