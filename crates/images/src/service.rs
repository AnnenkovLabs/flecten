//! A configured service with its address, key and headers put together.

use std::time::Duration;

use fl_base::{Result, env};
use fl_config::{HarnessConfig, ProviderConfig};
use fl_proto::image_generation::{
    ImageKeyNeed, ImageServiceConfig, image_dialect_of, image_protocol_of, image_service_address,
    image_service_meta,
};
use fl_provider_wire::normalize_base_url;
use reqwest::Url;

use crate::error::{ImageErrorKind, invalid};
use crate::types::ImageService;

const DEFAULT_TIMEOUT_MS: u64 = 300_000;

/// The key of a chat provider, by its name and settings.
pub type ResolveProviderKey<'a> =
    dyn Fn(&str, &ProviderConfig) -> Result<Option<String>> + Send + Sync + 'a;

/// The name a service is shown under.
pub fn image_service_name(id: &str, entry: Option<&ImageServiceConfig>) -> String {
    entry
        .and_then(|entry| entry.name.clone())
        .or_else(|| image_service_meta(id).map(|meta| meta.name.to_owned()))
        .unwrap_or_else(|| id.to_owned())
}

/// The variable that holds the key of a service.
pub fn image_key_env(id: &str, entry: Option<&ImageServiceConfig>) -> Option<String> {
    // An address the person typed in must not receive the catalog service's environment key.
    if let Some(own) = entry.and_then(|entry| entry.api_key_env.clone()) {
        return Some(own);
    }
    let meta = image_service_meta(id)?;
    let typed_address = entry.is_some_and(|entry| entry.base_url.is_some());
    (!typed_address || meta.base_url.is_empty())
        .then(|| meta.api_key_env.map(str::to_owned))
        .flatten()
}

fn same_origin(left: &str, right: &str) -> bool {
    matches!((Url::parse(left), Url::parse(right)), (Ok(left), Ok(right))
        if left.origin() == right.origin())
}

/// Puts the address, key and headers of a configured service together, or says what is missing.
pub fn resolve_image_service(
    config: &HarnessConfig,
    id: &str,
    provider_key: &ResolveProviderKey,
) -> Result<ImageService> {
    let entry = config
        .images
        .as_ref()
        .and_then(|images| images.services.get(id));
    let name = image_service_name(id, entry);
    let auth = |message: String| ImageErrorKind::Auth.error(message);
    let Some(protocol) = image_protocol_of(id, entry) else {
        return Err(invalid(format!("{name} has no API format in Settings")));
    };

    let mut base_url = image_service_address(id, entry);
    let mut headers = entry.map(|entry| entry.headers.clone()).unwrap_or_default();
    let mut proxy = entry.and_then(|entry| entry.proxy.clone());
    let api_key = match entry.and_then(|entry| entry.provider.as_deref()) {
        Some(provider) => {
            let Some(shared) = config.providers.get(provider) else {
                return Err(auth(format!(
                    "{name} uses the removed provider \"{provider}\""
                )));
            };
            let address = normalize_base_url(&shared.base_url);
            // The provider's key stays on the provider's own host.
            if !same_origin(&address, &base_url) {
                base_url = address;
            }
            let key = provider_key(provider, shared).map_err(|error| auth(error.message))?;
            let mut merged = shared.headers.clone();
            merged.extend(headers);
            headers = merged;
            proxy = proxy.or_else(|| shared.proxy.clone());
            key
        }
        None => image_key_env(id, entry)
            .and_then(|name| env::text(&name))
            .or_else(|| entry.and_then(|entry| entry.api_key.clone())),
    };
    let api_key = api_key.filter(|key| !key.is_empty());
    if base_url.is_empty() {
        return Err(invalid(format!("{name} needs an address in Settings")));
    }
    let key_required =
        image_service_meta(id).is_some_and(|meta| meta.key == ImageKeyNeed::Required);
    if api_key.is_none() && key_required && headers.is_empty() {
        return Err(auth(format!("{name} needs an API key in Settings")));
    }
    let timeout = entry
        .and_then(|entry| entry.timeout_ms)
        .unwrap_or(DEFAULT_TIMEOUT_MS);
    Ok(ImageService {
        id: id.to_owned(),
        name,
        protocol,
        dialect: image_dialect_of(id),
        base_url,
        api_key,
        headers,
        proxy: proxy.filter(|proxy| !proxy.is_empty()),
        timeout: Duration::from_millis(timeout),
        chat_model: entry.and_then(|entry| entry.chat_model.clone()),
        workflow: entry.and_then(|entry| entry.workflow.clone()),
    })
}
