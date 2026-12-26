//! Web search settings and the provider catalog's types.

mod providers;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::check::{join, opt_len, range, strings};
use crate::{Issue, Validate, parsed, str_enum};

pub use providers::WEB_SEARCH_PROVIDERS;

str_enum!(
    /// AI search providers first, then classic and privacy web search.
    WebSearchProviderId {
        Tavily = "tavily", Exa = "exa", Perplexity = "perplexity", Linkup = "linkup",
        Parallel = "parallel", You = "you", Firecrawl = "firecrawl", Jina = "jina", Kagi = "kagi",
        Valyu = "valyu", Brave = "brave", Serper = "serper", Serpapi = "serpapi",
        GoogleCse = "google-cse", Bing = "bing", Mojeek = "mojeek", Searxng = "searxng",
        Duckduckgo = "duckduckgo", Custom = "custom",
    }
);
str_enum!(WebSearchCategory { Ai = "ai", Web = "web" });
str_enum!(WebSearchDepth { Fast = "fast", Balanced = "balanced", Deep = "deep" });
str_enum!(WebSearchFreshness { Any = "any", Day = "day", Week = "week", Month = "month", Year = "year" });
str_enum!(WebSearchSafeSearch { Off = "off", Moderate = "moderate", Strict = "strict" });
str_enum!(WebSearchFallback { Duckduckgo = "duckduckgo", Auto = "auto", None = "none" });
str_enum!(WebSearchTopic { General = "general", News = "news", Finance = "finance" });
str_enum!(WebSearchKeySource { Env = "env", Stored = "stored", None = "none" });
str_enum!(HttpMethod { Get = "GET", Post = "POST" });
str_enum!(WebSearchAuth { Required = "required", Optional = "optional", None = "none" });
str_enum!(WebSearchAgentHint { Freshness = "freshness", DomainFilter = "domainFilter" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WebSearchProviderConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_results: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth: Option<WebSearchDepth>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safe_search: Option<WebSearchSafeSearch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_answer: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_content: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<WebSearchTopic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<HttpMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_param: Option<String>,
}

/// The `webSearch` settings; `default()` is what an empty section means.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
pub struct WebSearchConfig {
    pub provider: WebSearchProviderId,
    pub fallback: WebSearchFallback,
    pub max_results: u64,
    pub timeout_ms: u64,
    pub depth: WebSearchDepth,
    pub freshness: WebSearchFreshness,
    pub safe_search: WebSearchSafeSearch,
    pub include_answer: bool,
    pub include_content: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    pub allowed_domains: Vec<String>,
    pub blocked_domains: Vec<String>,
    pub providers: IndexMap<WebSearchProviderId, WebSearchProviderConfig>,
}

impl Default for WebSearchConfig {
    fn default() -> Self {
        WebSearchConfig {
            provider: WebSearchProviderId::Duckduckgo,
            fallback: WebSearchFallback::Duckduckgo,
            max_results: 8,
            timeout_ms: 15_000,
            depth: WebSearchDepth::Balanced,
            freshness: WebSearchFreshness::Any,
            safe_search: WebSearchSafeSearch::Moderate,
            include_answer: true,
            include_content: false,
            language: None,
            region: None,
            allowed_domains: Vec::new(),
            blocked_domains: Vec::new(),
            providers: IndexMap::new(),
        }
    }
}

/// Which options a provider offers; `None` and empty mean it has no such option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebSearchOptionsSpec {
    /// Highest number of results.
    pub max_results: Option<u64>,
    pub depth: &'static [WebSearchDepth],
    /// "tri" or "binary".
    pub safe_search: Option<&'static str>,
    /// "ai" or "answerBox".
    pub include_answer: Option<&'static str>,
    /// "markdown", "text", "excerpts" or "snippets".
    pub include_content: Option<&'static str>,
    pub mode: Option<&'static str>,
    pub engine: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebSearchProviderMeta {
    pub id: WebSearchProviderId,
    pub name: &'static str,
    pub short_name: &'static str,
    pub category: WebSearchCategory,
    pub default_base_url: &'static str,
    pub default_api_key_env: Option<&'static str>,
    pub extra_env_keys: &'static [&'static str],
    pub auth_mode: WebSearchAuth,
    pub requires_base_url: bool,
    pub requires_engine_id: bool,
    pub options: WebSearchOptionsSpec,
    pub agent_hints: &'static [WebSearchAgentHint],
}

pub const WEB_SEARCH_SECRET_PREFIX: &str = "web-search:";

/// The name under which a provider's key is stored.
pub fn web_search_secret_key(id: WebSearchProviderId) -> String {
    format!("{WEB_SEARCH_SECRET_PREFIX}{}", id.as_str())
}

pub fn web_search_provider_meta(id: WebSearchProviderId) -> &'static WebSearchProviderMeta {
    &WEB_SEARCH_PROVIDERS[id as usize]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchProviderInfo {
    pub id: WebSearchProviderId,
    pub name: String,
    pub category: WebSearchCategory,
    pub api_key_set: bool,
    pub key_source: WebSearchKeySource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_configured: Option<String>,
    pub headers_count: u64,
    pub configured: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebSearchHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchTestResult {
    pub ok: bool,
    pub provider: WebSearchProviderId,
    pub message: String,
    pub latency_ms: u64,
    pub count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results: Option<Vec<WebSearchHit>>,
}

fn timeout_and_results(
    timeout: Option<u64>,
    results: Option<u64>,
    path: &str,
) -> Result<(), Issue> {
    if let Some(timeout) = timeout {
        range(timeout as f64, 1_000.0, 120_000.0, path, "timeoutMs")?;
    }
    results.map_or(Ok(()), |results| {
        range(results as f64, 1.0, 20.0, path, "maxResults")
    })
}

impl Validate for WebSearchProviderConfig {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        for (value, key) in [
            (&self.base_url, "baseUrl"),
            (&self.api_key, "apiKey"),
            (&self.api_key_env, "apiKeyEnv"),
            (&self.proxy, "proxy"),
            (&self.engine_id, "engineId"),
            (&self.model, "model"),
            (&self.mode, "mode"),
            (&self.category, "category"),
            (&self.engine, "engine"),
            (&self.query_param, "queryParam"),
        ] {
            opt_len(value, 1, usize::MAX, path, key)?;
        }
        timeout_and_results(self.timeout_ms, self.max_results, path)
    }
}

impl Validate for WebSearchConfig {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        timeout_and_results(Some(self.timeout_ms), Some(self.max_results), path)?;
        opt_len(&self.language, 1, 16, path, "language")?;
        opt_len(&self.region, 1, 16, path, "region")?;
        strings(
            &self.allowed_domains,
            50,
            1,
            usize::MAX,
            path,
            "allowedDomains",
        )?;
        strings(
            &self.blocked_domains,
            50,
            1,
            usize::MAX,
            path,
            "blockedDomains",
        )?;
        for (id, config) in &mut self.providers {
            config.validate(&join(&join(path, "providers"), id.as_str()))?;
        }
        Ok(())
    }
}

parsed!(WebSearchProviderConfig, WebSearchConfig);
