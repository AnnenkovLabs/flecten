//! What one provider is asked with: its settings, address, key and the request.

use std::collections::BTreeMap;

use fl_base::error::codes;
use fl_base::{Error, Result};
use fl_proto::web_search::{
    WebSearchAuth, WebSearchConfig, WebSearchDepth, WebSearchFreshness, WebSearchHit,
    WebSearchProviderConfig, WebSearchProviderId, WebSearchProviderMeta, WebSearchSafeSearch,
    WebSearchTopic, web_search_provider_meta,
};

/// Variables of the session first, then those of the process.
pub(super) struct Env<'a>(pub &'a BTreeMap<String, String>);

impl Env<'_> {
    /// Trimmed, or nothing when unset or blank.
    pub(super) fn get(&self, name: &str) -> Option<String> {
        match self.0.get(name) {
            Some(value) => Some(value.trim().to_owned()).filter(|value| !value.is_empty()),
            None => fl_base::env::text(name),
        }
    }

    pub(super) fn searxng_url(&self) -> Option<String> {
        self.get("FLECTEN_SEARXNG_URL")
            .or_else(|| self.get("SEARXNG_URL"))
    }
}

pub(super) struct Request {
    pub query: String,
    pub max_results: u64,
    pub depth: WebSearchDepth,
    pub freshness: WebSearchFreshness,
    pub safe_search: WebSearchSafeSearch,
    pub include_answer: bool,
    pub include_content: bool,
    pub topic: Option<WebSearchTopic>,
    pub category: Option<String>,
    pub language: Option<String>,
    pub region: Option<String>,
    pub allowed: Vec<String>,
    pub blocked: Vec<String>,
}

pub(super) struct Output {
    pub results: Vec<WebSearchHit>,
    pub answer: Option<String>,
}

impl From<Vec<WebSearchHit>> for Output {
    fn from(results: Vec<WebSearchHit>) -> Self {
        Self {
            results,
            answer: None,
        }
    }
}

/// One provider with the settings it has.
pub(super) struct Provider<'a> {
    pub id: WebSearchProviderId,
    pub meta: &'static WebSearchProviderMeta,
    pub entry: WebSearchProviderConfig,
    pub env: &'a Env<'a>,
}

fn set(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

impl<'a> Provider<'a> {
    pub(super) fn new(id: WebSearchProviderId, config: &WebSearchConfig, env: &'a Env<'a>) -> Self {
        let entry = config.providers.get(&id).cloned().unwrap_or_default();
        Self {
            id,
            meta: web_search_provider_meta(id),
            entry,
            env,
        }
    }

    /// The configured address, else the default one, without a slash at the end.
    pub(super) fn base_url(&self) -> String {
        let from_env = || {
            let searxng = self.id == WebSearchProviderId::Searxng;
            searxng.then(|| self.env.searxng_url()).flatten()
        };
        let url = set(&self.entry.base_url)
            .map(str::to_owned)
            .or_else(from_env)
            .unwrap_or_else(|| self.meta.default_base_url.to_owned());
        url.strip_suffix('/').unwrap_or(&url).to_owned()
    }

    pub(super) fn key(&self) -> Option<String> {
        set(&self.entry.api_key_env)
            .into_iter()
            .chain(self.meta.default_api_key_env)
            .chain(self.meta.extra_env_keys.iter().copied())
            .find_map(|name| self.env.get(name))
            .or_else(|| set(&self.entry.api_key).map(str::to_owned))
    }

    pub(super) fn require_key(&self) -> Result<String> {
        self.key().ok_or_else(|| {
            let hint = set(&self.entry.api_key_env).or(self.meta.default_api_key_env);
            let hint = hint.map(|name| format!(" ({name})")).unwrap_or_default();
            let message = format!("{} requires an API key{hint}", self.meta.name);
            Error::new(codes::PROVIDER_FAILED, message)
        })
    }

    /// The Engine ID of Google Custom Search.
    pub(super) fn engine_id(&self) -> Option<String> {
        let configured = set(&self.entry.engine_id).map(str::to_owned);
        configured.or_else(|| self.env.get("GOOGLE_SEARCH_CX"))
    }

    pub(super) fn ready(&self) -> bool {
        (!self.meta.requires_base_url || !self.base_url().is_empty())
            && (!self.meta.requires_engine_id || self.engine_id().is_some())
            && (self.meta.auth_mode != WebSearchAuth::Required || self.key().is_some())
    }
}
