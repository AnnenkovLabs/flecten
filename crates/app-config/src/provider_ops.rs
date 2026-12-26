use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fl_base::{Abort, Error, Result, hash, time};
use fl_config::{HarnessConfig, ModelConfig, ProviderConfig, Verified};
use fl_ports::ConfigHost;
use fl_proto::model_name::format_model_name;
use fl_proto::provider_url::ProtocolHint;
use fl_provider_catalog::{CatalogProvider, ModelMetadata, catalog_providers, model_metadata};
use fl_provider_runtime::{ProbeResult, ProviderRegistry, ProviderTestResult};
use serde::Serialize;
use serde_json::Value;

use crate::model_listing::api_key;
use crate::{draft_provider_config, redact_provider_error};

const DRAFT_TTL: Duration = Duration::from_secs(5 * 60);
const BAD_DRAFT: &str = "provider draft token is invalid or expired";

/// Which provider a check is about.
#[derive(Debug, Clone, Default)]
pub struct ProviderTarget {
    pub provider_id: Option<String>,
    pub draft_token: Option<String>,
}

/// A catalog provider in the list of them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSummary {
    pub id: String,
    pub name: String,
    pub protocol: ProtocolHint,
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    pub model_count: usize,
}

pub(crate) fn record_probe(definition: &mut ProviderConfig, model: &str, probe: &ProbeResult) {
    let entry = definition
        .models
        .entry(model.to_owned())
        .or_insert_with(|| ModelConfig {
            name: Some(format_model_name(model)),
            ..ModelConfig::default()
        });
    entry.verified = Some(Verified {
        text: Some(probe.text),
        tools: Some(probe.tools),
        reasoning: probe.reasoning.filter(|reasoning| *reasoning),
        at: Some(time::now_iso()),
    });
}

pub(crate) fn redacted(mut probe: ProbeResult, definition: &ProviderConfig) -> ProbeResult {
    probe.error = probe
        .error
        .map(|error| redact_provider_error(&error, Some(definition)));
    probe
}

/// Provider checks, drafts, probes and model refresh: everything that talks to a provider.
pub struct ProviderOps {
    pub(crate) cwd: PathBuf,
    pub(crate) host: Arc<dyn ConfigHost>,
    pub(crate) registry: ProviderRegistry,
    drafts: Mutex<HashMap<String, (ProviderConfig, Instant)>>,
}

impl ProviderOps {
    pub fn new(cwd: &Path, host: Arc<dyn ConfigHost>, registry: ProviderRegistry) -> Self {
        Self {
            cwd: cwd.to_owned(),
            host,
            registry,
            drafts: Mutex::default(),
        }
    }

    fn drafts(&self) -> MutexGuard<'_, HashMap<String, (ProviderConfig, Instant)>> {
        let mut drafts = self.drafts.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        drafts.retain(|_, (_, expires)| *expires > now);
        drafts
    }

    /// Forgets every draft.
    pub fn clear_drafts(&self) {
        self.drafts().clear();
    }

    /// Keeps an unsaved provider for five minutes and gives the token that names it.
    pub fn register_draft(&self, provider: Value, provider_id: Option<&str>) -> Result<String> {
        let provider = draft_provider_config(provider, &self.host.config(), provider_id)?;
        let token = hash::uuid();
        let expires = Instant::now() + DRAFT_TTL;
        self.drafts().insert(token.clone(), (provider, expires));
        Ok(token)
    }

    pub(crate) fn saved(&self, id: &str) -> Result<ProviderConfig> {
        let found = self.host.config().providers.get(id).cloned();
        found.ok_or_else(|| Error::invalid(format!("unknown provider: {id}")))
    }

    fn target(&self, target: &ProviderTarget) -> Result<ProviderConfig> {
        if let Some(token) = &target.draft_token {
            let found = self
                .drafts()
                .get(token)
                .map(|(provider, _)| provider.clone());
            return found.ok_or_else(|| Error::invalid(BAD_DRAFT));
        }
        match &target.provider_id {
            Some(id) => self.saved(id),
            None => Err(Error::invalid("providerId or draftToken is required")),
        }
    }

    /// The limits and abilities of one model, from the provider or the catalogs.
    pub async fn model_metadata(
        &self,
        target: &ProviderTarget,
        model: &str,
        refresh: bool,
    ) -> Result<ModelMetadata> {
        let definition = self.target(target)?;
        let name = target.provider_id.as_ref().or(target.draft_token.as_ref());
        let name = name.map_or("metadata", String::as_str);
        let mut warnings = Vec::new();
        let key = api_key(name, &definition).await.unwrap_or_else(|error| {
            warnings.push(error.message);
            None
        });
        let key = key.as_deref();
        let signal = Abort::new();
        let mut result = model_metadata(&self.cwd, &definition, model, key, refresh, &signal).await;
        warnings.append(&mut result.warnings);
        result.warnings = warnings
            .iter()
            .map(|warning| redact_provider_error(warning, Some(&definition)))
            .collect();
        Ok(result)
    }

    /// One request that shows whether the provider and model answer.
    pub async fn test(&self, target: &ProviderTarget, model: &str) -> Result<ProviderTestResult> {
        let definition = self.target(target)?;
        let name = target.provider_id.as_ref().or(target.draft_token.as_ref());
        let name = name.map_or("test", String::as_str);
        let mut result = self.registry.test_provider(&definition, model, name).await;
        if !result.ok {
            result.message = redact_provider_error(&result.message, Some(&definition));
        }
        Ok(result)
    }

    /// The providers of the public catalog.
    pub async fn catalog_list(&self) -> Vec<CatalogSummary> {
        let providers = catalog_providers(&self.cwd).await;
        let summary = |entry: CatalogProvider| CatalogSummary {
            model_count: entry.models.len(),
            id: entry.id,
            name: entry.name,
            protocol: entry.protocol,
            base_url: entry.base_url,
            api_key_env: entry.api_key_env.filter(|name| !name.is_empty()),
        };
        providers.into_iter().map(summary).collect()
    }

    /// One provider of the public catalog with its models.
    pub async fn catalog_provider(&self, id: &str) -> Option<CatalogProvider> {
        let providers = catalog_providers(&self.cwd).await;
        providers.into_iter().find(|entry| entry.id == id)
    }

    /// Asks the model what it can do and saves the answer with its entry.
    pub async fn probe_model(&self, id: &str, model: &str) -> Result<ProbeResult> {
        let definition = self.saved(id)?;
        let probe = self.registry.probe_model(id, &definition, model).await;
        let probe = redacted(probe, &definition);
        let (id, model, found) = (id.to_owned(), model.to_owned(), probe.clone());
        // Settings saved during the probe stay: only this entry changes.
        let change = move |current: &HarnessConfig| {
            let mut next = current.clone();
            if let Some(provider) = next.providers.get_mut(&id) {
                record_probe(provider, &model, &found);
            }
            Ok(next)
        };
        self.host.commit(Box::new(change), Vec::new()).await?;
        Ok(probe)
    }
}
