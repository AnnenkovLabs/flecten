//! The order of providers, their fallbacks and the test of one from the settings.

use std::time::Instant;

use fl_base::BoxFuture;
use fl_ports::ToolContext;
use fl_proto::web_search::{
    WEB_SEARCH_PROVIDERS, WebSearchConfig, WebSearchDepth, WebSearchFallback, WebSearchFreshness,
    WebSearchHit, WebSearchProviderId, WebSearchTestResult, WebSearchTopic,
};
use serde::Deserialize;

use super::adapters;
use super::domains::{filter_by_domains, merge_domains};
use super::provider::{Env, Output, Provider, Request};

/// The arguments of `web_search`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SearchArgs {
    pub query: String,
    pub max_results: Option<f64>,
    pub freshness: Option<WebSearchFreshness>,
    pub depth: Option<WebSearchDepth>,
    pub topic: Option<WebSearchTopic>,
    pub category: Option<String>,
    pub language: Option<String>,
    pub region: Option<String>,
    pub allowed_domains: Vec<String>,
    pub blocked_domains: Vec<String>,
}

/// What a search found and who answered.
#[derive(Debug, Clone)]
pub struct SearchExecution {
    pub provider: WebSearchProviderId,
    pub fallback_from: Option<WebSearchProviderId>,
    pub answer: Option<String>,
    pub results: Vec<WebSearchHit>,
}

/// The request for one provider and the number of results to keep.
fn request(
    provider: &Provider<'_>,
    config: &WebSearchConfig,
    args: &SearchArgs,
) -> (Request, usize) {
    let entry = &provider.entry;
    let cap = provider.meta.options.max_results.unwrap_or(20);
    let asked = args.max_results.map(|count| count as u64);
    let limit = asked
        .or(entry.max_results)
        .unwrap_or(config.max_results)
        .max(1)
        .min(cap);
    let allowed = merge_domains(&config.allowed_domains, &args.allowed_domains);
    let blocked = merge_domains(&config.blocked_domains, &args.blocked_domains);
    // A filtered search asks for more, so that enough is left.
    let filtered = !allowed.is_empty() || !blocked.is_empty();
    let request = Request {
        query: args.query.clone(),
        max_results: if filtered {
            limit.max(12).min(cap)
        } else {
            limit
        },
        depth: args.depth.or(entry.depth).unwrap_or(config.depth),
        freshness: args.freshness.unwrap_or(config.freshness),
        safe_search: entry.safe_search.unwrap_or(config.safe_search),
        include_answer: entry.include_answer.unwrap_or(config.include_answer),
        include_content: entry.include_content.unwrap_or(config.include_content),
        topic: args.topic.or(entry.topic),
        category: args.category.clone().or_else(|| entry.category.clone()),
        language: args.language.clone().or_else(|| config.language.clone()),
        region: args.region.clone().or_else(|| config.region.clone()),
        allowed,
        blocked,
    };
    (request, limit as usize)
}

async fn one(
    id: WebSearchProviderId,
    config: &WebSearchConfig,
    env: &Env<'_>,
    args: &SearchArgs,
    context: &ToolContext,
) -> Result<Output, String> {
    let provider = Provider::new(id, config, env);
    let (request, limit) = request(&provider, config, args);
    let mut output = adapters::search(&provider, &request, config, context).await?;
    output.results = filter_by_domains(output.results, &request.allowed, &request.blocked);
    output.results.truncate(limit);
    Ok(output)
}

/// Searches with the configured provider and its fallbacks. Without settings it takes whatever the
/// environment has a key for, then DuckDuckGo.
pub async fn execute_web_search(
    args: &SearchArgs,
    context: &ToolContext,
) -> Result<SearchExecution, String> {
    use WebSearchProviderId::{Brave, Duckduckgo, Searxng, Tavily};
    let env = Env(&context.env);
    let unset = context.web_search.is_none();
    let config = context.web_search.as_deref().cloned().unwrap_or_default();
    let candidates = if unset {
        let mut order = Vec::new();
        order.extend(env.get("TAVILY_API_KEY").map(|_| Tavily));
        order.extend(env.get("BRAVE_API_KEY").map(|_| Brave));
        order.extend(env.searxng_url().map(|_| Searxng));
        order.push(Duckduckgo);
        order
    } else {
        let mut order = vec![config.provider];
        match config.fallback {
            WebSearchFallback::Auto => {
                order.extend(
                    WEB_SEARCH_PROVIDERS
                        .iter()
                        .map(|meta| meta.id)
                        .filter(|&id| {
                            id != config.provider
                                && id != Duckduckgo
                                && Provider::new(id, &config, &env).ready()
                        }),
                );
                if !order.contains(&Duckduckgo) {
                    order.push(Duckduckgo);
                }
            }
            WebSearchFallback::Duckduckgo if config.provider != Duckduckgo => {
                order.push(Duckduckgo);
            }
            _ => {}
        }
        order
    };
    let mut reported = String::from("Web search failed");
    for (index, &id) in candidates.iter().enumerate() {
        match one(id, &config, &env, args, context).await {
            Ok(output) => {
                return Ok(SearchExecution {
                    provider: id,
                    fallback_from: (!unset && index > 0).then_some(config.provider),
                    answer: output.answer,
                    results: output.results,
                });
            }
            // The configured provider's error says most; without settings the last one does.
            Err(error) if unset || index == 0 => reported = error,
            Err(_) => {}
        }
        if context.signal.is_aborted() {
            break;
        }
    }
    Err(reported)
}

/// Asks one provider for up to five results, for the button in the settings.
pub fn test_web_search_provider(
    id: WebSearchProviderId,
    config: WebSearchConfig,
    query: String,
    context: ToolContext,
) -> BoxFuture<'static, WebSearchTestResult> {
    Box::pin(async move {
        let started = Instant::now();
        let env = Env(&context.env);
        let args = SearchArgs {
            query,
            max_results: Some(5.0),
            ..SearchArgs::default()
        };
        let found = one(id, &config, &env, &args, &context).await;
        let latency_ms = started.elapsed().as_millis() as u64;
        let name = Provider::new(id, &config, &env).meta.name;
        match found {
            Ok(mut output) => {
                output.results.truncate(5);
                let count = output.results.len();
                WebSearchTestResult {
                    ok: true,
                    provider: id,
                    message: format!("{name}: {count} results"),
                    latency_ms,
                    count: count as u64,
                    answer: output
                        .answer
                        .filter(|answer| !answer.is_empty())
                        .map(|answer| fl_base::utf16::head(&answer, 400).to_owned()),
                    results: Some(output.results),
                }
            }
            Err(message) => WebSearchTestResult {
                ok: false,
                provider: id,
                message,
                latency_ms,
                count: 0,
                answer: None,
                results: None,
            },
        }
    })
}
