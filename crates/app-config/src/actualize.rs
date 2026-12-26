//! `provider.actualize`: the model list of one provider, loaded again and repaired.

use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Error, Result};
use fl_config::{HarnessConfig, ModelConfig};
use fl_provider_catalog::{actualize_models, sync_catalog};
use fl_provider_runtime::ProbeResult;
use indexmap::IndexMap;
use serde::Serialize;

use crate::model_listing::{api_key, listed_models};
use crate::provider_ops::{ProviderOps, record_probe, redacted};
use crate::refresh_merge::same_connection;
use crate::{pick_fallback_model, reconcile_provider_models};

/// What a model refresh changed. The app adds its own `info` before it replies.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Actualized {
    pub provider_id: String,
    pub model_metadata_baseline: IndexMap<String, ModelConfig>,
    pub models: usize,
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    pub warnings: Vec<String>,
    pub probed_model: String,
    pub probe: ProbeResult,
}

impl ProviderOps {
    /// Loads the provider's models again, repairs what pointed at removed ones and probes one.
    pub async fn actualize_provider(&self, id: &str) -> Result<Actualized> {
        let started = self.saved(id)?;
        let key = api_key(id, &started).await?;
        sync_catalog(&self.cwd).await;
        let several_urls = started.protocol_base_urls.as_ref().is_some_and(|urls| {
            let urls = [
                &urls.openai_chat,
                &urls.openai_responses,
                &urls.anthropic_messages,
                &urls.gemini,
            ];
            urls.iter().filter(|url| url.is_some()).count() > 1
        });
        let several = several_urls
            || (started.models.values())
                .any(|entry| entry.protocol.is_some_and(|p| p != started.protocol));
        let protocol = (!several).then_some(started.protocol);
        let listed = listed_models(&self.cwd, &started, key, protocol).await?;
        let (discovered, urls, mut warnings) = (listed.models, listed.urls, listed.warnings);
        let Some(first) = discovered.keys().next().cloned() else {
            return Err(Error::invalid(
                "Provider returned no models; changes were not applied.",
            ));
        };

        let config = self.host.config();
        let mut preview = (*config).clone();
        let mut definition = started.clone();
        definition.models = actualize_models(&started.models, &discovered, None).models;
        if let Some(urls) = &urls {
            definition.protocol_base_urls = Some(urls.clone());
        }
        preview.providers.insert(id.to_owned(), definition.clone());
        reconcile_provider_models(&mut preview, id);
        let probed_model = if preview.provider == id {
            preview.model
        } else {
            pick_fallback_model(&definition.models).map_or(first, str::to_owned)
        };
        let probe = self
            .registry
            .probe_model(id, &definition, &probed_model)
            .await;
        let probe = redacted(probe, &definition);

        let applied = Arc::new(Mutex::new(None));
        let change = {
            let (id, model, probe) = (id.to_owned(), probed_model.clone(), probe.clone());
            let (discovered, applied) = (discovered.clone(), applied.clone());
            move |current: &HarnessConfig| {
                let mut next = current.clone();
                let Some(target) = next.providers.get_mut(&id) else {
                    return Ok(next);
                };
                if !same_connection(target, &started) {
                    return Ok(next);
                }
                let merged = actualize_models(&target.models, &discovered, None);
                target.models = merged.models;
                if let Some(urls) = urls.filter(|urls| *urls != Default::default()) {
                    target.protocol_base_urls = Some(urls);
                }
                target.model_metadata_baseline = Some(discovered);
                let repairs = reconcile_provider_models(&mut next, &id);
                if let Some(provider) = next.providers.get_mut(&id) {
                    record_probe(provider, &model, &probe);
                }
                let updated: Vec<String> = merged.updated.into_iter().map(|e| e.id).collect();
                *applied.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some((merged.added, updated, merged.removed, repairs));
                Ok(next)
            }
        };
        self.host.commit(Box::new(change), Vec::new()).await?;
        let applied = applied
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some((added, updated, removed, repairs)) = applied else {
            return Err(Error::invalid(format!(
                "Provider {id} changed while its models were loading; changes were not applied."
            )));
        };
        warnings.extend(repairs);
        Ok(Actualized {
            provider_id: id.to_owned(),
            models: discovered.len(),
            model_metadata_baseline: discovered,
            added,
            updated,
            removed,
            warnings,
            probed_model,
            probe,
        })
    }
}
