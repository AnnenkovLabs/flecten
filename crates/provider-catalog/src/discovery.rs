//! What a provider offers: its own model list, completed by the catalogs and local servers.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::error::codes;
use fl_base::strings::dash_slug;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::{ModelConfig, Protocol, ProtocolBaseUrls, validate_model};
use fl_proto::model_name::format_model_name;
use fl_provider_wire::{
    HttpErrors, ProviderFetch, ProviderFetchOptions, create_provider_fetch, normalize_base_url,
};
use indexmap::{IndexMap, IndexSet};
use serde::Serialize;
use serde_json::Value;

use crate::agent_one::load_agent_one;
use crate::auto::discover_auto;
use crate::catalog::load_models_dev;
use crate::discovery_models::listed;
use crate::explicit::discover_explicit;
use crate::fetch_headers::auth_headers;
use crate::identity::ModelIndex;
use crate::local::{discover_local, merge_local};
use crate::models_dev::CatalogProvider;
use crate::names::provider_name_from_url;
use crate::routing::{set_url, url_of};
use crate::source::CatalogLoadOptions;

/// What to ask and with which credentials.
#[derive(Clone, Default)]
pub struct DiscoverInput {
    /// None to find out which protocols the address speaks.
    pub protocol: Option<Protocol>,
    pub base_url: String,
    pub api_key: Option<String>,
    pub headers: IndexMap<String, String>,
    pub proxy: Option<String>,
    pub transport_timeout_ms: Option<u64>,
    pub transport_idle_timeout_ms: Option<u64>,
    pub signal: Abort,
}

/// A provider as it described itself.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverResult {
    pub provider_id: String,
    pub provider_name: String,
    pub protocol: Protocol,
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_base_urls: Option<ProtocolBaseUrls>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_protocols: Option<Vec<Protocol>>,
    pub models: IndexMap<String, ModelConfig>,
    pub warnings: Vec<String>,
}

/// `top` wins field by field wherever it says something.
pub(crate) fn overlay(base: &ModelConfig, top: &ModelConfig) -> ModelConfig {
    let merged = serde_json::to_value(base).and_then(|mut base| {
        if let (Value::Object(base), Value::Object(top)) = (&mut base, serde_json::to_value(top)?) {
            base.extend(top);
        }
        fl_base::json::from_value(base)
    });
    merged.unwrap_or_else(|_| top.clone())
}

/// The API's facts over the catalog's, with limits that fit the context window.
fn merge_model(api: &ModelConfig, known: Option<&ModelConfig>) -> (ModelConfig, Option<String>) {
    let mut merged = known.map_or_else(|| api.clone(), |known| overlay(known, api));
    if api.reasoning_levels.as_ref().is_some_and(Vec::is_empty) {
        merged.reasoning_levels = known.and_then(|known| known.reasoning_levels.clone());
    }
    let mut clamped = None;
    let Some(context) = merged.context else {
        return (merged, clamped);
    };
    if let Some(raw) = merged.output.filter(|output| *output > context) {
        let fits = known.and_then(|k| k.output).filter(|o| *o <= context);
        let output = fits.unwrap_or(context);
        merged.output = Some(output);
        clamped = Some(format!("clamped output limit {raw} to {output}"));
    }
    if merged.input.is_some_and(|input| input > context) {
        let fits = known.and_then(|k| k.input).filter(|i| *i <= context);
        merged.input = Some(fits.unwrap_or(context));
    }
    (merged, clamped)
}

struct Collected<'a> {
    catalog: ModelIndex<'a>,
    fallback: ModelIndex<'a>,
    models: IndexMap<String, ModelConfig>,
    warnings: Vec<String>,
}

impl Collected<'_> {
    fn add(&mut self, id: String, api: &ModelConfig, protocol: Option<Protocol>, base_url: &str) {
        let known = self
            .catalog
            .find(&id, Some(base_url))
            .or_else(|| self.fallback.find_fallback(&id));
        let (mut model, clamped) = merge_model(api, known.as_ref());
        if let Some(protocol) = protocol {
            model.protocol = Some(protocol);
        }
        let name = format_model_name(&id);
        if let Err(issue) = validate_model(&mut model) {
            let warning = format!(
                "{name}: dropped invalid metadata ({}: {})",
                issue.path, issue.message
            );
            self.warnings.push(warning);
            return;
        }
        self.models.insert(id, model);
        if let Some(clamped) = clamped {
            self.warnings.push(format!("{name}: {clamped}"));
        }
        if known.is_none() {
            self.warnings.push(format!(
                "{name}: no catalog metadata, using API fields only"
            ));
        }
    }
}

fn transport(input: &DiscoverInput) -> Result<Arc<dyn ProviderFetch>> {
    create_provider_fetch(ProviderFetchOptions {
        proxy: input.proxy.clone().filter(|proxy| !proxy.is_empty()),
        timeout: input.transport_timeout_ms.map(Duration::from_millis),
        idle_timeout: input.transport_idle_timeout_ms.map(Duration::from_millis),
        http_errors: HttpErrors::Answer,
        ..Default::default()
    })
}

fn known_provider<'a>(
    catalog: &'a IndexMap<String, CatalogProvider>,
    base_url: &str,
) -> Option<&'a CatalogProvider> {
    let target = normalize_base_url(base_url);
    let same = |url: &str| normalize_base_url(url) == target;
    catalog.values().find(|provider| {
        same(&provider.base_url)
            || provider.protocol_base_urls.as_ref().is_some_and(|urls| {
                Protocol::ALL
                    .iter()
                    .any(|&protocol| url_of(urls, protocol).is_some_and(same))
            })
    })
}

async fn discover(cwd: std::path::PathBuf, input: DiscoverInput) -> Result<DiscoverResult> {
    let options = CatalogLoadOptions {
        signal: input.signal.clone(),
        ..Default::default()
    };
    let (catalog, fallback) = futures_util::future::join(
        load_models_dev(&cwd, options.clone()),
        load_agent_one(&cwd, options),
    )
    .await;
    input.signal.check()?;
    let mut collected = Collected {
        catalog: ModelIndex::of_catalog(&catalog),
        fallback: ModelIndex::of_models(&fallback),
        models: IndexMap::new(),
        warnings: Vec::new(),
    };
    let fetch = transport(&input)?;
    let (protocol, base_url, mut protocol_base_urls, mut detected) = match input.protocol {
        None => {
            let auto = discover_auto(&input, fetch.as_ref()).await?;
            for entry in auto.entries {
                let own = Some(entry.protocol).filter(|own| *own != auto.protocol);
                collected.add(entry.id, &entry.model, own, &auto.base_url);
            }
            let detected = auto.detected_protocols;
            (
                auto.protocol,
                auto.base_url,
                auto.protocol_base_urls,
                detected,
            )
        }
        Some(protocol) => {
            let found = discover_explicit(&input, protocol, fetch.as_ref()).await?;
            let mut seen = IndexSet::new();
            for item in found
                .items
                .into_iter()
                .filter_map(|raw| listed(raw, protocol))
            {
                if !seen.insert(item.id.trim().to_lowercase()) {
                    let message = format!(
                        "{} discovery returned duplicate model id \"{}\"",
                        protocol.as_str(),
                        item.id
                    );
                    return Err(Error::new(codes::PROVIDER_FAILED, message));
                }
                collected.add(item.id, &item.model, None, &found.base_url);
            }
            (protocol, found.base_url, None, vec![protocol])
        }
    };
    let Collected {
        mut models,
        mut warnings,
        ..
    } = collected;

    let headers = auth_headers(
        Protocol::OpenaiChat,
        input.api_key.as_deref(),
        &input.headers,
    )?;
    let local = discover_local(&base_url, &headers, &input.signal).await;
    merge_local(&mut models, &local.models);
    if !local.sources.is_empty() {
        warnings.push(format!("native discovery: {}", local.sources.join(", ")));
    }
    models.retain(|id, model| match validate_model(model) {
        Ok(()) => true,
        Err(issue) => {
            warnings.push(format!(
                "{}: dropped invalid native metadata ({}: {})",
                format_model_name(id),
                issue.path,
                issue.message
            ));
            false
        }
    });

    let known = known_provider(&catalog, &base_url);
    if let Some(known_urls) = known.and_then(|known| known.protocol_base_urls.as_ref()) {
        let used: IndexSet<Protocol> = std::iter::once(protocol)
            .chain(models.values().filter_map(|model| model.protocol))
            .collect();
        if used.len() > 1 {
            let mut urls = protocol_base_urls.clone().unwrap_or_default();
            if url_of(&urls, protocol).is_none() {
                set_url(&mut urls, protocol, base_url.clone());
            }
            for &other in &used {
                if let Some(url) = url_of(known_urls, other)
                    && url_of(&urls, other).is_none()
                {
                    set_url(&mut urls, other, url.to_owned());
                }
            }
            protocol_base_urls = Some(urls);
            detected = used.into_iter().collect();
        }
    }
    let provider_name = known.map_or_else(
        || provider_name_from_url(&base_url),
        |known| known.name.clone(),
    );
    let mut provider_id: String = dash_slug(&provider_name).chars().take(40).collect();
    if provider_id.is_empty() {
        "provider".clone_into(&mut provider_id);
    }
    Ok(DiscoverResult {
        provider_id,
        provider_name,
        protocol,
        base_url,
        protocol_base_urls,
        detected_protocols: Some(detected),
        models,
        warnings,
    })
}

/// Lists a provider's models with everything known about them. Sends no generation request
/// beyond the empty probes of automatic discovery.
pub fn discover_provider(
    cwd: &Path,
    input: DiscoverInput,
) -> BoxFuture<'static, Result<DiscoverResult>> {
    Box::pin(discover(cwd.to_owned(), input))
}
