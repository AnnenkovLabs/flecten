//! Lays a finished model refresh over the settings as they are now, keeping manual edits.

use fl_config::{HarnessConfig, ModelConfig, ProtocolBaseUrls, ProviderConfig};
use fl_provider_catalog::{ActualizeOptions, actualize_models};
use indexmap::{IndexMap, IndexSet};

use crate::model_families::{fields, model_from};
use crate::reconcile_provider_models;

/// Whether both entries reach the same service the same way.
pub(crate) fn same_connection(left: &ProviderConfig, right: &ProviderConfig) -> bool {
    left.protocol == right.protocol
        && left.base_url == right.base_url
        && left.proxy == right.proxy
        && left.headers == right.headers
        && left.api_key == right.api_key
        && left.api_key_env == right.api_key_env
        && left.auth == right.auth
        && left.transport == right.transport
        && left.transport_timeout_ms == right.transport_timeout_ms
}

fn merged_urls(old: Option<&ProtocolBaseUrls>, new: ProtocolBaseUrls) -> ProtocolBaseUrls {
    let old = old.cloned().unwrap_or_default();
    ProtocolBaseUrls {
        openai_chat: new.openai_chat.or(old.openai_chat),
        openai_responses: new.openai_responses.or(old.openai_responses),
        anthropic_messages: new.anthropic_messages.or(old.anthropic_messages),
        gemini: new.gemini.or(old.gemini),
    }
}

/// The automatic value of each field to remember. A field the person set keeps its old value, so
/// that the edit stays recognised.
fn snapshot(
    current: &ModelConfig,
    started: Option<&ModelConfig>,
    previous: Option<&ModelConfig>,
    incoming: &ModelConfig,
    refreshed: Option<&ModelConfig>,
    overwrite: bool,
) -> ModelConfig {
    let now = fields(current);
    let started = started.map(fields).unwrap_or_default();
    let before = previous.map(fields).unwrap_or_default();
    let new = fields(incoming);
    let refreshed = refreshed.map(fields).unwrap_or_default();
    let mut snapshot = before.clone();
    snapshot.extend(new.clone());
    let keys: IndexSet<&String> = now.keys().chain(before.keys()).chain(new.keys()).collect();
    for key in keys {
        let changed_meanwhile = now.get(key) != started.get(key);
        let manual = started.get(key) != before.get(key);
        let rejected = new
            .get(key)
            .is_some_and(|value| refreshed.get(key) != Some(value));
        if !changed_meanwhile && !rejected && (!manual || overwrite) {
            continue;
        }
        match before.get(key) {
            Some(value) => snapshot.insert(key.clone(), value.clone()),
            None => snapshot.shift_remove(key),
        };
    }
    model_from(snapshot, incoming)
}

/// The settings with the refreshed models, or `None` when the provider was removed, turned off or
/// moved while the request ran.
pub(crate) fn apply_refresh(
    current: &HarnessConfig,
    id: &str,
    started: &ProviderConfig,
    models: &IndexMap<String, ModelConfig>,
    urls: Option<ProtocolBaseUrls>,
) -> Option<HarnessConfig> {
    let provider = current.providers.get(id)?;
    let policy = provider.model_auto_refresh.as_ref().filter(|p| p.enabled)?;
    if !same_connection(provider, started) {
        return None;
    }
    let mut target = provider.clone();
    if let Some(urls) = urls.filter(|urls| *urls != ProtocolBaseUrls::default()) {
        target.protocol_base_urls = Some(merged_urls(target.protocol_base_urls.as_ref(), urls));
    }
    let refreshed = actualize_models(
        &started.models,
        models,
        Some(ActualizeOptions {
            baseline: started.model_metadata_baseline.as_ref(),
            overwrite_manual: policy.overwrite_manual,
        }),
    );
    // An edit saved while discovery was running wins even in overwrite mode.
    let edits = ActualizeOptions {
        baseline: Some(&started.models),
        overwrite_manual: false,
    };
    target.models = actualize_models(&provider.models, &refreshed.models, Some(edits)).models;
    let mut baseline = provider.model_metadata_baseline.clone().unwrap_or_default();
    baseline.extend(models.clone());
    for (model, incoming) in models {
        let Some(now) = provider.models.get(model) else {
            continue;
        };
        let previous = started
            .model_metadata_baseline
            .as_ref()
            .and_then(|b| b.get(model));
        let entry = snapshot(
            now,
            started.models.get(model),
            previous,
            incoming,
            refreshed.models.get(model),
            policy.overwrite_manual,
        );
        baseline.insert(model.clone(), entry);
    }
    for removed in &refreshed.removed {
        if !target.models.contains_key(removed) && provider.models.contains_key(removed) {
            baseline.shift_remove(removed);
        }
    }
    target.model_metadata_baseline = Some(baseline);
    let mut next = current.clone();
    next.providers.insert(id.to_owned(), target);
    reconcile_provider_models(&mut next, id);
    Some(next)
}
