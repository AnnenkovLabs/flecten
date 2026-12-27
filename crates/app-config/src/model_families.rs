use std::collections::HashMap;
use std::path::Path;

use fl_base::json::JsonObject;
use fl_config::{HarnessConfig, ModelConfig, ProviderConfig};
use fl_proto::model_variants::{effort_families, split_effort};
use fl_provider_catalog::{find_catalog_model, find_catalog_models};
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;

/// What a level takes from its base model. Its own reasoning controls are deliberately absent.
const INHERITED: [&str; 20] = [
    "context",
    "input",
    "output",
    "tools",
    "reasoning",
    "vision",
    "audio",
    "video",
    "pdf",
    "computerUse",
    "promptCache",
    "structuredOutput",
    "temperature",
    "attachment",
    "cost",
    "knowledge",
    "releaseDate",
    "canonicalId",
    "modalities",
    "variants",
];

/// The set fields of a model under their names in the settings file.
pub(crate) fn fields(model: &ModelConfig) -> JsonObject {
    match serde_json::to_value(model) {
        Ok(Value::Object(fields)) => fields,
        _ => JsonObject::new(),
    }
}

/// The model with these fields, or `fallback` when they do not make one.
pub(crate) fn model_from(fields: JsonObject, fallback: &ModelConfig) -> ModelConfig {
    fl_base::json::from_value(Value::Object(fields)).unwrap_or_else(|_| fallback.clone())
}

/// `top` laid over `model`.
fn overlaid(model: &ModelConfig, top: &JsonObject) -> ModelConfig {
    let mut merged = fields(model);
    merged.extend(top.clone());
    model_from(merged, model)
}

fn inherit(member: &ModelConfig, base: &ModelConfig) -> JsonObject {
    let base_fields = fields(base);
    let member_fields = fields(member);
    let context = member.context.or(base.context);
    let mut filled = JsonObject::new();
    for key in INHERITED {
        if member_fields.contains_key(key) {
            continue;
        }
        if let Some(value) = base_fields.get(key) {
            // The settings reject limits above the window, so a gateway's smaller window wins.
            let too_big = matches!(key, "input" | "output")
                && context
                    .zip(value.as_u64())
                    .is_some_and(|(window, limit)| limit > window);
            if !too_big {
                filled.insert(key.to_owned(), value.clone());
            }
        }
    }
    filled
}

/// Marks the ids that are effort levels of one model; `known` holds the catalog's entries.
pub fn mark_model_families(provider: &mut ProviderConfig, known: &HashMap<String, ModelConfig>) {
    let ids: Vec<String> = provider.models.keys().cloned().collect();
    let families = effort_families(&ids, &|id| known.contains_key(id));
    for id in ids {
        let Some(base) = families.get(&id) else {
            if let Some(model) = provider.models.get_mut(&id) {
                model.effort_of = None;
            }
            continue;
        };
        let source = provider
            .models
            .get(base)
            .or_else(|| known.get(base))
            .cloned();
        let Some(model) = provider.models.get_mut(&id) else {
            continue;
        };
        let mut filled = source.map_or_else(JsonObject::new, |source| inherit(model, &source));
        filled.insert("effortOf".to_owned(), base.clone().into());
        *model = overlaid(model, &filled);
        let baseline = provider
            .model_metadata_baseline
            .get_or_insert_with(IndexMap::new);
        let entry = baseline.entry(id).or_default();
        *entry = overlaid(entry, &filled);
    }
}

/// What the catalog knows of the effort levels among the models of each provider, and of the
/// models that they may be levels of.
async fn known_models(cwd: &Path, config: &HarnessConfig) -> Vec<HashMap<String, ModelConfig>> {
    let mut asked = Vec::new();
    let mut places = Vec::new();
    for (place, provider) in config.providers.values().enumerate() {
        let splits = provider
            .models
            .keys()
            .filter_map(|id| Some((id, split_effort(id)?)));
        let ids: IndexSet<String> = splits
            .flat_map(|(id, split)| [id.clone(), split.base])
            .collect();
        for id in ids {
            asked.push((id, Some(provider.base_url.clone())));
            places.push(place);
        }
    }
    let found = find_catalog_models(cwd, asked.clone()).await;
    let mut known = vec![HashMap::new(); config.providers.len()];
    for ((place, (id, _)), model) in places.into_iter().zip(asked).zip(found) {
        known[place].extend(model.map(|model| (id, model)));
    }
    known
}

/// Fills what the active model's entry leaves out from the catalog.
pub async fn hydrate_active_model(config: &mut HarnessConfig, cwd: &Path) {
    let id = config.model.clone();
    let Some(definition) = config.providers.get_mut(&config.provider) else {
        return;
    };
    // API prices and limits do not apply to a subscription.
    if definition.sign_in.is_some() {
        return;
    }
    let current = definition.models.get(&id);
    if current.is_some_and(|m| {
        m.context.is_some_and(|c| c > 0) && m.output.is_some_and(|o| o > 0) && m.reasoning.is_some()
    }) {
        return;
    }
    let Some(known) = find_catalog_model(cwd, &id, Some(&definition.base_url)).await else {
        return;
    };
    let merged = current.map_or_else(
        || known.clone(),
        |current| overlaid(&known, &fields(current)),
    );
    definition.models.insert(id.clone(), merged);
    definition
        .model_metadata_baseline
        .get_or_insert_with(IndexMap::new)
        .insert(id, known);
}

/// Fills in what a loaded config does not say about its models.
pub async fn hydrate_models(mut config: HarnessConfig, cwd: &Path) -> HarnessConfig {
    hydrate_active_model(&mut config, cwd).await;
    let known = known_models(cwd, &config).await;
    for (provider, known) in config.providers.values_mut().zip(&known) {
        mark_model_families(provider, known);
    }
    config
}
