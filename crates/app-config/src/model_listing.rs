//! Keys and model lists of a saved provider.

use std::path::Path;

use fl_base::{Abort, Result};
use fl_config::{ModelConfig, ProtocolBaseUrls, ProviderConfig};
use fl_proto::provider_url::ProtocolHint;
use fl_provider_catalog::{DiscoverInput, discover_provider};
use fl_provider_runtime::{chatgpt_pool, fetch_chatgpt_models, resolve_api_key};
use indexmap::IndexMap;

/// `resolve_api_key` off the runtime: an auth command blocks.
pub(crate) async fn api_key(id: &str, definition: &ProviderConfig) -> Result<Option<String>> {
    let (id, definition) = (id.to_owned(), definition.clone());
    let resolve = move || resolve_api_key(&id, &definition);
    fl_base::task::blocking("resolve api key", Box::new(resolve)).await
}

/// What a provider says it has.
pub(crate) struct Listed {
    pub models: IndexMap<String, ModelConfig>,
    pub urls: Option<ProtocolBaseUrls>,
    pub warnings: Vec<String>,
}

/// The models the provider lists now; `protocol` is `None` to find out which it speaks.
pub(crate) async fn listed_models(
    cwd: &Path,
    definition: &ProviderConfig,
    api_key: Option<String>,
    protocol: Option<ProtocolHint>,
) -> Result<Listed> {
    if definition.sign_in.is_some() {
        let models = fetch_chatgpt_models(chatgpt_pool(), &Abort::new(), None).await?;
        return Ok(Listed {
            models,
            urls: None,
            warnings: Vec::new(),
        });
    }
    let input = DiscoverInput {
        protocol,
        base_url: definition.base_url.clone(),
        api_key,
        headers: definition.headers.clone(),
        proxy: definition.proxy.clone(),
        transport_timeout_ms: definition.transport_timeout_ms,
        transport_idle_timeout_ms: None,
        signal: Abort::new(),
    };
    let found = discover_provider(cwd, input).await?;
    Ok(Listed {
        models: found.models,
        urls: found.protocol_base_urls,
        warnings: found.warnings,
    })
}
