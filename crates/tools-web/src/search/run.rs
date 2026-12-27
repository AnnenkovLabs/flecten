//! The order of providers, their fallbacks and the test of one from the settings.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fl_base::error::codes;
use fl_base::{BoxFuture, Error, Result};
use fl_ports::ToolContext;
use fl_proto::web_search::{
    WEB_SEARCH_PROVIDERS, WebSearchConfig, WebSearchDepth, WebSearchFallback, WebSearchFreshness,
    WebSearchHit, WebSearchProviderId, WebSearchTestResult, WebSearchTopic,
};
use serde::Deserialize;

use super::adapters;
use super::domains::{filter_by_domains, merge_domains, scoped_query};
use super::provider::{Env, Output, Provider, Request};
use crate::html::collapse_inline;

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
    /// Why `fallback_from` gave no results.
    pub fallback_reason: Option<String>,
    /// The age that was asked for and that the provider cannot filter by.
    pub unfiltered_age: Option<WebSearchFreshness>,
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
    let query = if adapters::takes_domains(provider.id) {
        args.query.clone()
    } else {
        scoped_query(&args.query, &allowed)
    };
    let request = Request {
        query,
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

/// How long the settings let one provider take.
fn patience(provider: &Provider<'_>, config: &WebSearchConfig) -> Duration {
    Duration::from_millis(provider.entry.timeout_ms.unwrap_or(config.timeout_ms))
}

/// How long a provider that failed is asked after the others.
const REST: Duration = Duration::from_secs(5 * 60);

/// A provider as it is set up: with another address or key it is worth asking at once.
type SetUp = (WebSearchProviderId, String, Option<String>);

/// When each provider that failed last did so, and what it said.
type Failures = HashMap<SetUp, (Instant, String)>;

fn failures() -> MutexGuard<'static, Failures> {
    static FAILURES: LazyLock<Mutex<Failures>> = LazyLock::new(Mutex::default);
    FAILURES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set_up(id: WebSearchProviderId, config: &WebSearchConfig, env: &Env<'_>) -> SetUp {
    let provider = Provider::new(id, config, env);
    (id, provider.base_url(), provider.key())
}

/// What a provider said when it failed a moment ago.
fn recent_failure(set_up: &SetUp) -> Option<String> {
    let failures = failures();
    let (failed, message) = failures.get(set_up)?;
    (failed.elapsed() < REST).then(|| message.clone())
}

/// A failure in the words of the line that names the fallback.
fn in_brief(error: &Error) -> String {
    collapse_inline(fl_base::utf16::head(&error.message, 200))
}

/// What one provider found, and the age filter it could not apply.
async fn one(
    id: WebSearchProviderId,
    config: &WebSearchConfig,
    env: &Env<'_>,
    args: &SearchArgs,
    context: &ToolContext,
    time_left: Duration,
) -> Result<(Output, Option<WebSearchFreshness>)> {
    let provider = Provider::new(id, config, env);
    let (request, limit) = request(&provider, config, args);
    let timeout = patience(&provider, config).min(time_left);
    let found = adapters::search(&provider, &request, timeout, context).await;
    match &found {
        Ok(_) => drop(failures().remove(&set_up(id, config, env))),
        Err(_) if context.signal.is_aborted() => {}
        Err(error) => {
            let failed = (Instant::now(), in_brief(error));
            failures().insert(set_up(id, config, env), failed);
        }
    }
    let mut output = found?;
    output.results = filter_by_domains(output.results, &request.allowed, &request.blocked);
    output.results.truncate(limit);
    let unfiltered =
        (!adapters::filters_by_age(id, request.freshness)).then_some(request.freshness);
    Ok((output, unfiltered))
}

/// Searches with the configured provider and its fallbacks. Without settings it takes whatever the
/// environment has a key for, then DuckDuckGo. A provider that finds nothing passes the search on
/// like one that fails, and one that failed a moment ago is asked last.
pub async fn execute_web_search(
    args: &SearchArgs,
    context: &ToolContext,
) -> Result<SearchExecution> {
    use WebSearchProviderId::{Brave, Duckduckgo, Searxng, Tavily};
    let env = Env(&context.env);
    let unset = context.web_search.is_none();
    let config = context.web_search.as_deref().cloned().unwrap_or_default();
    let mut candidates = if unset {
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
    let wanted = candidates[0];
    candidates.sort_by_cached_key(|&id| recent_failure(&set_up(id, &config, &env)).is_some());
    let first = Provider::new(candidates[0], &config, &env);
    // Three waits of the first provider: a chain of dead ones does not add up to minutes.
    let budget = patience(&first, &config).saturating_mul(3);
    let started = tokio::time::Instant::now();
    let mut reported = Error::new(codes::PROVIDER_FAILED, "Web search failed");
    let mut reason = recent_failure(&set_up(wanted, &config, &env)).unwrap_or_default();
    let mut nothing = None;
    for &id in &candidates {
        let time_left = budget.saturating_sub(started.elapsed());
        if time_left.is_zero() {
            break;
        }
        match one(id, &config, &env, args, context, time_left).await {
            Ok((output, unfiltered_age)) => {
                let found = SearchExecution {
                    provider: id,
                    fallback_from: (id != wanted).then_some(wanted),
                    fallback_reason: (id != wanted).then(|| reason.clone()),
                    unfiltered_age,
                    answer: output.answer.filter(|answer| !answer.is_empty()),
                    results: output.results,
                };
                if !found.results.is_empty() || found.answer.is_some() {
                    return Ok(found);
                }
                if id == wanted {
                    reason = "no results".into();
                }
                nothing.get_or_insert(found);
            }
            Err(error) => {
                if id == wanted {
                    reason = in_brief(&error);
                }
                // The configured provider's error says most; without settings the last one does.
                if unset || id == wanted {
                    reported = error;
                }
            }
        }
        if context.signal.is_aborted() {
            break;
        }
    }
    nothing.ok_or(reported)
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
        let found = one(id, &config, &env, &args, &context, Duration::MAX).await;
        let latency_ms = started.elapsed().as_millis() as u64;
        let name = Provider::new(id, &config, &env).meta.name;
        match found {
            Ok((mut output, _)) => {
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
            Err(error) => WebSearchTestResult {
                ok: false,
                provider: id,
                message: error.message,
                latency_ms,
                count: 0,
                answer: None,
                results: None,
            },
        }
    })
}
