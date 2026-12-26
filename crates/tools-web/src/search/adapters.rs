//! How each provider is asked and how its answer is read.

mod ai;
mod web;

use std::time::Duration;

use fl_ports::ToolContext;
use fl_proto::web_search::{WebSearchConfig, WebSearchHit, WebSearchProviderId as Id};
use serde_json::Value;

use super::http::{Call, send};
use super::provider::{Output, Provider, Request};

/// What one search needs besides the request.
pub(super) struct Link<'a> {
    provider: &'a Provider<'a>,
    context: &'a ToolContext,
    timeout: Duration,
}

impl Link<'_> {
    async fn text(&self, call: Call, key: Option<&str>) -> Result<String, String> {
        send(call, self.provider, key, self.timeout, self.context).await
    }

    /// The answer as JSON; `null` when it is none.
    async fn json(&self, call: Call, key: Option<&str>) -> Result<Value, String> {
        let text = self.text(call, key).await?;
        Ok(fl_base::json::parse(&text).unwrap_or_default())
    }
}

pub(super) async fn search(
    provider: &Provider<'_>,
    request: &Request,
    config: &WebSearchConfig,
    context: &ToolContext,
) -> Result<Output, String> {
    let timeout = Duration::from_millis(provider.entry.timeout_ms.unwrap_or(config.timeout_ms));
    let link = Link {
        provider,
        context,
        timeout,
    };
    match provider.id {
        Id::Tavily => ai::tavily(&link, request).await,
        Id::Exa => ai::exa(&link, request).await,
        Id::Perplexity => ai::perplexity(&link, request).await,
        Id::Linkup => ai::linkup(&link, request).await,
        Id::Parallel => ai::parallel(&link, request).await,
        Id::You => ai::you(&link, request).await,
        Id::Firecrawl => ai::firecrawl(&link, request).await,
        Id::Jina => ai::jina(&link, request).await,
        Id::Kagi => ai::kagi(&link, request).await,
        Id::Valyu => ai::valyu(&link, request).await,
        Id::Brave => web::brave(&link, request).await,
        Id::Serper => web::serper(&link, request).await,
        Id::Serpapi => web::serpapi(&link, request).await,
        Id::GoogleCse => web::google_cse(&link, request).await,
        Id::Bing => web::bing(&link, request).await,
        Id::Mojeek => web::mojeek(&link, request).await,
        Id::Searxng => web::searxng(&link, request).await,
        Id::Duckduckgo => web::duckduckgo(&link, request).await,
        Id::Custom => web::custom(&link, request).await,
    }
}

/// The first of `keys` with text, trimmed.
fn text(item: &Value, keys: &[&str]) -> String {
    keys.iter()
        .filter_map(|key| item.get(key)?.as_str())
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or_default()
        .to_owned()
}

fn answer(item: &Value, key: &str) -> Option<String> {
    Some(text(item, &[key])).filter(|answer| !answer.is_empty())
}

/// The entries of a list that have an address; one without a title is named by it.
fn hits(
    list: &Value,
    url: &[&str],
    title: &[&str],
    snippet: impl Fn(&Value) -> String,
) -> Vec<WebSearchHit> {
    let items = list.as_array().map(Vec::as_slice).unwrap_or_default();
    items
        .iter()
        .filter_map(|item| {
            let url = text(item, url);
            if url.is_empty() {
                return None;
            }
            let mut title = text(item, title);
            if title.is_empty() {
                title = url.clone();
            }
            Some(WebSearchHit {
                title,
                snippet: snippet(item),
                url,
            })
        })
        .collect()
}

/// `hits` of a list with `url` and `title` fields.
fn plain(list: &Value, snippet: &[&str]) -> Vec<WebSearchHit> {
    hits(list, &["url"], &["title"], |item| text(item, snippet))
}

/// Adds the field when there is a value.
fn put(body: &mut Value, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        body[key] = value.into();
    }
}

/// The list, unless it is empty.
fn filled(list: &[String]) -> Option<Vec<String>> {
    (!list.is_empty()).then(|| list.to_vec())
}

/// The first day a result may be from.
fn since(freshness: fl_proto::web_search::WebSearchFreshness) -> Option<String> {
    let days = fresh(freshness, [1, 7, 30, 365])?;
    let at = fl_base::time::iso(fl_base::time::now_ms() - days * 86_400_000);
    at.get(..10).map(str::to_owned)
}

/// The value for a day, week, month or year; nothing for any time.
fn fresh<T: Copy>(
    freshness: fl_proto::web_search::WebSearchFreshness,
    values: [T; 4],
) -> Option<T> {
    use fl_proto::web_search::WebSearchFreshness as F;
    let [day, week, month, year] = values;
    match freshness {
        F::Any => None,
        F::Day => Some(day),
        F::Week => Some(week),
        F::Month => Some(month),
        F::Year => Some(year),
    }
}
