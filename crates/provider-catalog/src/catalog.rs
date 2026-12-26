//! The models.dev catalog as the rest of the harness asks for it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::BoxFuture;
use fl_base::strings::locale_compare;
use fl_base::time::{epoch_ms, iso, now_ms};
use fl_config::ProviderConfig;
use indexmap::IndexMap;
use serde::Serialize;

use crate::agent_one::load_agent_one;
use crate::lookup::answer_again;
use crate::models_dev::{CatalogProvider, parse_models_dev};
use crate::source::{
    CACHE_TTL, Catalog, CatalogLoadOptions, CatalogSource, Memo, SourceSpec, cache_path,
    catalog_last_error, load_source,
};
use crate::wanted::Wanted;

const MODELS_DEV_URL: &str = "https://models.dev/api.json";

pub(crate) static MEMO: Memo<Catalog<CatalogProvider>> = Memo::new();

static SPEC: SourceSpec<CatalogProvider> = SourceSpec {
    source: CatalogSource::ModelsDev,
    file: "models-dev.json",
    url: MODELS_DEV_URL,
    accept: "application/json",
    memo: &MEMO,
    parse: |text| parse_models_dev(text, None),
    parse_cache: parse_models_dev,
    cache: None,
};

/// The providers of models.dev; empty when neither the network nor the cache has them.
pub fn load_models_dev(
    cwd: &Path,
    options: CatalogLoadOptions,
) -> BoxFuture<'static, Arc<IndexMap<String, CatalogProvider>>> {
    let cwd = cwd.to_owned();
    Box::pin(async move { load_source(&cwd, &SPEC, &options, None).await })
}

/// `load_models_dev`, but from disk only the models that can answer the lookup.
pub(crate) async fn load_models_dev_for(
    cwd: &Path,
    wanted: Arc<Wanted>,
) -> Arc<IndexMap<String, CatalogProvider>> {
    load_source(cwd, &SPEC, &CatalogLoadOptions::default(), Some(wanted)).await
}

/// How current and how large the catalogs are.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    pub stale: bool,
    pub providers: usize,
    pub models: usize,
    pub fallback_models: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

async fn status(cwd: PathBuf) -> CatalogStatus {
    let catalog = load_models_dev(&cwd, CatalogLoadOptions::default()).await;
    let fallback = load_agent_one(&cwd, CatalogLoadOptions::default()).await;
    let updated = std::fs::metadata(cache_path(&cwd, SPEC.file))
        .and_then(|info| info.modified())
        .ok()
        .map(epoch_ms);
    CatalogStatus {
        updated_at: updated.map(iso),
        stale: updated.is_none_or(|at| now_ms() - at > CACHE_TTL.as_millis() as i64),
        providers: catalog.len(),
        models: catalog.values().map(|provider| provider.models.len()).sum(),
        fallback_models: fallback.len(),
        error: catalog_last_error(None),
    }
}

/// The state of the catalogs, loading them if needed.
pub fn catalog_status(cwd: &Path) -> BoxFuture<'static, CatalogStatus> {
    Box::pin(status(cwd.to_owned()))
}

/// Fetches both catalogs again and reports their state.
pub fn sync_catalog(cwd: &Path) -> BoxFuture<'static, CatalogStatus> {
    let cwd = cwd.to_owned();
    Box::pin(async move {
        let force = CatalogLoadOptions {
            force: true,
            ..Default::default()
        };
        futures_util::future::join(
            load_models_dev(&cwd, force.clone()),
            load_agent_one(&cwd, force),
        )
        .await;
        answer_again(&cwd).await;
        status(cwd).await
    })
}

/// The providers of the catalog, ordered by name.
pub fn catalog_providers(cwd: &Path) -> BoxFuture<'static, Vec<CatalogProvider>> {
    let catalog = load_models_dev(cwd, CatalogLoadOptions::default());
    Box::pin(async move {
        let mut providers: Vec<CatalogProvider> = catalog.await.values().cloned().collect();
        providers.sort_by(|left, right| locale_compare(&left.name, &right.name));
        providers
    })
}

/// Settings for a provider picked from the catalog.
pub fn provider_from_catalog(provider: &CatalogProvider) -> ProviderConfig {
    ProviderConfig {
        protocol: provider.protocol,
        protocol_base_urls: provider.protocol_base_urls.clone(),
        base_url: provider.base_url.clone(),
        api_key_env: provider.api_key_env.clone(),
        name: Some(provider.name.clone()),
        models: provider.models.clone(),
        model_metadata_baseline: Some(provider.models.clone()),
        ..Default::default()
    }
}
