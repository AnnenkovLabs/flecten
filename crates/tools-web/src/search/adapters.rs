//! How each provider is asked and how its answer is read.

mod ai;
mod web;

use std::time::Duration;

use fl_base::Result;
use fl_ports::ToolContext;
use fl_proto::web_search::{WebSearchFreshness, WebSearchHit, WebSearchProviderId as Id};
use serde_json::Value;

use super::http::{Call, send, unrecognized};
use super::provider::{Output, Provider, Request};

/// What one search needs besides the request.
pub(super) struct Link<'a> {
    provider: &'a Provider<'a>,
    context: &'a ToolContext,
    timeout: Duration,
}

impl Link<'_> {
    async fn text(&self, call: Call, key: Option<&str>) -> Result<String> {
        send(call, self.provider, key, self.timeout, self.context).await
    }

    async fn json(&self, call: Call, key: Option<&str>) -> Result<Value> {
        let text = self.text(call, key).await?;
        fl_base::json::parse(&text).map_err(|_| unrecognized("a body that is no JSON"))
    }
}

/// The list of results at the first of `paths` that has one. A service that leaves the list out
/// when it found nothing marks its answers with the field at `marker`; an answer with neither is
/// not an answer of that service.
fn listed<'a>(data: &'a Value, paths: &[&str], marker: Option<&str>) -> Result<&'a Value> {
    let mut lists = paths.iter().filter_map(|path| data.pointer(path));
    if let Some(list) = lists.find(|list| list.is_array()) {
        return Ok(list);
    }
    if marker.is_some_and(|marker| data.pointer(marker).is_some()) {
        return Ok(&Value::Null);
    }
    Err(unrecognized("JSON without a list of results"))
}

pub(super) async fn search(
    provider: &Provider<'_>,
    request: &Request,
    timeout: Duration,
    context: &ToolContext,
) -> Result<Output> {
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

/// Whether the service can keep to results of this age.
pub(super) fn filters_by_age(id: Id, freshness: WebSearchFreshness) -> bool {
    match id {
        Id::Jina | Id::Kagi | Id::Mojeek | Id::Custom => freshness == WebSearchFreshness::Any,
        Id::Bing => freshness != WebSearchFreshness::Year,
        _ => true,
    }
}

/// Whether the service takes the domains of a search itself; the others get them in the query.
/// The endpoint of one's own is asked as written.
pub(super) fn takes_domains(id: Id) -> bool {
    matches!(
        id,
        Id::Tavily | Id::Exa | Id::Perplexity | Id::Linkup | Id::Parallel | Id::Valyu | Id::Custom
    )
}

/// The text of a page a result brought along, as long as an excerpt may be.
fn excerpt(item: &Value, keys: &[&str]) -> String {
    fl_base::utf16::head(&text(item, keys), 4000).to_owned()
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
