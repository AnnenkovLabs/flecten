//! Metadata of one model. Sends no generation request and changes no saved settings.

use std::path::Path;

use fl_base::{Abort, BoxFuture};
use fl_config::{ModelConfig, ProviderConfig};
use fl_proto::model_name::format_model_name;
use serde::Serialize;

use crate::catalog::sync_catalog;
use crate::discovery::{DiscoverInput, discover_provider};
use crate::lookup::find_catalog_model;

/// What is known about one model, and what went wrong while asking.
#[derive(Debug, Clone, Serialize)]
pub struct ModelMetadata {
    pub model: ModelConfig,
    pub warnings: Vec<String>,
}

/// Asks the provider first and the catalogs when it does not list the model.
pub fn model_metadata(
    cwd: &Path,
    provider: &ProviderConfig,
    model_id: &str,
    api_key: Option<&str>,
    refresh: bool,
    signal: &Abort,
) -> BoxFuture<'static, ModelMetadata> {
    let cwd = cwd.to_owned();
    let model_id = model_id.to_owned();
    let input = DiscoverInput {
        protocol: Some(provider.protocol),
        base_url: provider.base_url.clone(),
        api_key: api_key.map(str::to_owned),
        headers: provider.headers.clone(),
        proxy: provider.proxy.clone(),
        transport_timeout_ms: provider.transport_timeout_ms,
        transport_idle_timeout_ms: None,
        signal: signal.clone(),
    };
    Box::pin(async move {
        if refresh {
            sync_catalog(&cwd).await;
        }
        let base_url = input.base_url.clone();
        let mut warnings = Vec::new();
        match discover_provider(&cwd, input).await {
            Ok(mut result) => {
                if let Some(model) = result.models.shift_remove(&model_id) {
                    return ModelMetadata {
                        model,
                        warnings: result.warnings,
                    };
                }
            }
            Err(error) => warnings.push(error.message),
        }
        let known = find_catalog_model(&cwd, &model_id, Some(&base_url)).await;
        let model = known.unwrap_or_else(|| ModelConfig {
            name: Some(format_model_name(&model_id)),
            source: Some("manual".to_owned()),
            ..Default::default()
        });
        ModelMetadata { model, warnings }
    })
}
