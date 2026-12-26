use fl_base::strings::{trim, trim_trailing_slashes};
use fl_base::{Error, Result};
use fl_proto::web_search::{
    WEB_SEARCH_PROVIDERS, WebSearchConfig, WebSearchKeySource, WebSearchProviderConfig,
    WebSearchProviderId, WebSearchProviderInfo, WebSearchProviderMeta, web_search_provider_meta,
    web_search_secret_key,
};

use crate::SECRET_MASK;
use crate::secret_collect::{Secrets, add_secret_headers};
use crate::secret_mask::mask_values;
use crate::secret_merge::{merge_values, reject_masked};

fn same_destination(
    id: WebSearchProviderId,
    input: &WebSearchProviderConfig,
    previous: &WebSearchProviderConfig,
) -> bool {
    let fallback = web_search_provider_meta(id).default_base_url;
    let address = |entry: &WebSearchProviderConfig| {
        trim_trailing_slashes(trim(entry.base_url.as_deref().unwrap_or(fallback))).to_owned()
    };
    address(input) == address(previous)
        && input.proxy.as_deref().unwrap_or("") == previous.proxy.as_deref().unwrap_or("")
}

pub(crate) fn sanitize_web_search(web_search: Option<&mut WebSearchConfig>) {
    for entry in web_search
        .into_iter()
        .flat_map(|c| c.providers.values_mut())
    {
        entry.api_key = None;
        mask_values(&mut entry.headers);
    }
}

pub(crate) fn merge_web_search_secrets(
    input: Option<&mut WebSearchConfig>,
    current: Option<&WebSearchConfig>,
    clear: &[String],
) -> Result<()> {
    for (&id, entry) in input.into_iter().flat_map(|c| c.providers.iter_mut()) {
        let previous = current.and_then(|c| c.providers.get(&id));
        let allow_mask = previous.is_some_and(|previous| same_destination(id, entry, previous));
        let cleared = clear.contains(&web_search_secret_key(id));
        let saved = previous
            .filter(|_| allow_mask)
            .and_then(|p| p.api_key.clone());
        let name = id.as_str();
        let api_key = match entry.api_key.take() {
            _ if cleared => None,
            Some(key) if key == SECRET_MASK => Some(saved.filter(|k| !k.is_empty()).ok_or_else(|| {
                Error::invalid(format!(
                    "web search provider \"{name}\": cannot keep a masked apiKey after changing baseUrl or proxy"
                ))
            })?),
            Some(key) => Some(key),
            None => saved,
        };
        let label = format!("web search provider \"{name}\" headers");
        if allow_mask {
            let headers = previous.map(|p| &p.headers);
            entry.headers = merge_values(&label, &entry.headers, headers)?;
        } else {
            reject_masked(&label, &entry.headers)?;
        }
        entry.api_key = api_key.filter(|key| !key.is_empty());
    }
    Ok(())
}

/// Variables that may hold the key, the configured one first.
fn env_names<'a>(
    meta: &'a WebSearchProviderMeta,
    entry: Option<&'a WebSearchProviderConfig>,
) -> impl Iterator<Item = &'a str> {
    let own = entry.and_then(|e| e.api_key_env.as_deref()).map(trim);
    own.into_iter()
        .chain(meta.default_api_key_env)
        .chain(meta.extra_env_keys.iter().copied())
        .filter(|name| !name.is_empty())
}

fn env_value(name: &str) -> Option<String> {
    let value = std::env::var(name).ok()?;
    Some(trim(&value).to_owned()).filter(|value| !value.is_empty())
}

pub(crate) fn collect_web_search_secrets(
    web_search: Option<&WebSearchConfig>,
    values: &mut Secrets,
) {
    for meta in WEB_SEARCH_PROVIDERS {
        let entry = web_search.and_then(|c| c.providers.get(&meta.id));
        if let Some(entry) = entry {
            values.extend(entry.api_key.clone().filter(|key| !key.is_empty()));
            add_secret_headers(values, Some(&entry.headers));
        }
        values.extend(env_names(meta, entry).filter_map(env_value));
    }
}

/// The active search provider and the state of each, for the settings screen.
pub fn web_search_provider_views(
    web_search: Option<&WebSearchConfig>,
) -> (WebSearchProviderId, Vec<WebSearchProviderInfo>) {
    let active = web_search.map_or(WebSearchProviderId::Duckduckgo, |c| c.provider);
    let view = |meta: &WebSearchProviderMeta| {
        let entry = web_search.and_then(|c| c.providers.get(&meta.id));
        let env_configured = env_names(meta, entry)
            .find(|name| env_value(name).is_some())
            .map(str::to_owned);
        let stored = entry.is_some_and(|e| e.api_key.as_deref().is_some_and(|k| !k.is_empty()));
        let key_source = if env_configured.is_some() {
            WebSearchKeySource::Env
        } else if stored {
            WebSearchKeySource::Stored
        } else {
            WebSearchKeySource::None
        };
        let api_key_set = key_source != WebSearchKeySource::None;
        let base_url = entry
            .and_then(|e| e.base_url.as_deref())
            .unwrap_or(meta.default_base_url);
        let engine = entry.and_then(|e| e.engine_id.as_deref()).map(trim);
        let has_engine = !meta.requires_engine_id
            || engine.is_some_and(|id| !id.is_empty())
            || env_value("GOOGLE_SEARCH_CX").is_some();
        let has_auth = meta.auth_mode.as_str() != "required" || api_key_set;
        WebSearchProviderInfo {
            id: meta.id,
            name: meta.name.to_owned(),
            category: meta.category,
            api_key_set,
            key_source,
            env_configured,
            headers_count: entry.map_or(0, |e| e.headers.len() as u64),
            configured: has_auth
                && (!meta.requires_base_url || !trim(base_url).is_empty())
                && has_engine,
            active: meta.id == active,
        }
    };
    (active, WEB_SEARCH_PROVIDERS.iter().map(view).collect())
}
