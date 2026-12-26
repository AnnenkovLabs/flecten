//! Discovery when the protocol is not known: ask all three and see which routes live.

use std::time::Duration;

use fl_base::error::codes;
use fl_base::{Error, Result};
use fl_config::{ModelConfig, Protocol, ProtocolBaseUrls};
use fl_proto::provider_url::clean_provider_base_url;
use fl_provider_wire::{HeaderMap, HeaderValue, HttpRequest, ProviderFetch, endpoint};
use futures_util::future::{OptionFuture, join3};
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;

use crate::auto_choice::{Seen, choose_protocol, no_list};
use crate::discovery::{DiscoverInput, overlay};
use crate::discovery_models::listed;
use crate::fetch_headers::auth_headers;
use crate::routing::set_url;
use crate::scan::{Scan, Target, scan};

const LIST_TIMEOUT: Duration = Duration::from_secs(12);
const PROBE_TIMEOUT: Duration = Duration::from_secs(6);

pub(crate) struct AutoEntry {
    pub id: String,
    pub model: ModelConfig,
    pub protocol: Protocol,
}

pub(crate) struct AutoOutput {
    pub protocol: Protocol,
    pub base_url: String,
    pub protocol_base_urls: Option<ProtocolBaseUrls>,
    pub detected_protocols: Vec<Protocol>,
    pub entries: Vec<AutoEntry>,
}

fn strip_suffix_of<'a>(value: &'a str, suffixes: &[&str]) -> &'a str {
    let lower = value.to_ascii_lowercase();
    suffixes
        .iter()
        .find(|suffix| lower.ends_with(**suffix))
        .map_or(value, |suffix| &value[..value.len() - suffix.len()])
}

/// The route exists unless the server says it does not, or refuses the key on it.
async fn route_alive(
    fetch: &dyn ProviderFetch,
    input: &DiscoverInput,
    url: String,
    headers: &HeaderMap,
) -> bool {
    let mut request = HttpRequest::post(&url, "{}".into());
    request.headers = headers.clone();
    let json = HeaderValue::from_static("application/json");
    request
        .headers
        .entry("content-type")
        .or_insert(json.clone());
    request.headers.entry("accept").or_insert(json);
    let signal = input.signal.with_timeout(PROBE_TIMEOUT);
    fetch
        .send(request, &signal)
        .await
        .is_ok_and(|response| ![401, 403, 404, 405, 501].contains(&response.status))
}

pub(crate) async fn discover_auto(
    input: &DiscoverInput,
    fetch: &dyn ProviderFetch,
) -> Result<AutoOutput> {
    use Protocol::{AnthropicMessages, Gemini, OpenaiChat, OpenaiResponses};
    let cleaned = clean_provider_base_url(&input.base_url).ok();
    let base = cleaned
        .as_ref()
        .map_or_else(|| input.base_url.trim(), |c| &c.base_url)
        .to_owned();
    let hint = cleaned.as_ref().and_then(|c| c.hinted_protocol);
    let root = strip_suffix_of(&base, &["/v1beta", "/v1alpha", "/v1"]);
    let gateway = strip_suffix_of(root, &["/openai", "/anthropic", "/google", "/gemini"]);
    let lower = base.to_ascii_lowercase();

    let key = input.api_key.as_deref();
    let openai_headers = auth_headers(OpenaiChat, key, &input.headers)?;
    let anthropic_headers = auth_headers(AnthropicMessages, key, &input.headers)?;
    let gemini_headers = auth_headers(Gemini, key, &input.headers)?;

    let openai_bases = IndexSet::from([
        base.clone(),
        if lower.ends_with("/v1") {
            String::new()
        } else {
            format!("{base}/v1")
        },
        format!("{root}/v1"),
        format!("{gateway}/openai/v1"),
    ]);
    let anthropic_bases = IndexSet::from([
        base.clone(),
        root.to_owned(),
        format!("{root}/anthropic"),
        format!("{gateway}/anthropic/v1"),
        format!("{gateway}/anthropic"),
    ]);
    let versioned = lower.ends_with("/v1beta") || lower.ends_with("/v1alpha");
    let gemini_bases = IndexSet::from([
        if versioned {
            base.clone()
        } else {
            String::new()
        },
        format!("{root}/v1beta"),
        base.clone(),
        format!("{gateway}/google/v1beta"),
        format!("{gateway}/gemini/v1beta"),
    ]);
    let target = Target {
        fetch,
        signal: &input.signal,
        timeout: LIST_TIMEOUT,
    };
    let (openai, anthropic, gemini) = join3(
        scan(&target, &openai_bases, OpenaiChat, &openai_headers),
        scan(
            &target,
            &anthropic_bases,
            AnthropicMessages,
            &anthropic_headers,
        ),
        scan(&target, &gemini_bases, Gemini, &gemini_headers),
    )
    .await;
    input.signal.check()?;
    let statuses = [openai.statuses, anthropic.statuses, gemini.statuses].concat();
    let (openai, anthropic, gemini) = (openai.found, anthropic.found, gemini.found);
    if openai.is_none() && anthropic.is_none() && gemini.is_none() {
        return Err(no_list(&base, &statuses));
    }

    let base_of = |scan: &Option<Scan>| scan.as_ref().map(|scan| scan.base_url.clone());
    let openai_base = base_of(&openai).unwrap_or_else(|| format!("{root}/v1"));
    let anthropic_base = base_of(&anthropic).unwrap_or_else(|| root.to_owned());
    let gemini_base = base_of(&gemini).unwrap_or_else(|| format!("{root}/v1beta"));
    let probed = openai.is_some() || anthropic.is_some();
    let probe = |url: String, headers| {
        OptionFuture::from(probed.then(|| route_alive(fetch, input, url, headers)))
    };
    let (chat, responses, messages) = join3(
        probe(endpoint(&openai_base, "/chat/completions"), &openai_headers),
        probe(endpoint(&openai_base, "/responses"), &openai_headers),
        probe(
            endpoint(&anthropic_base, "/v1/messages"),
            &anthropic_headers,
        ),
    )
    .await;
    let mut live: IndexSet<Protocol> = [
        (chat == Some(true), OpenaiChat),
        (responses == Some(true), OpenaiResponses),
        (messages == Some(true), AnthropicMessages),
        (gemini.is_some(), Gemini),
    ]
    .into_iter()
    .filter_map(|(alive, protocol)| alive.then_some(protocol))
    .collect();
    // Strict servers reject an empty POST although their model list answered.
    if live.is_empty() {
        if openai.is_some() {
            let responses = hint == Some(OpenaiResponses);
            live.insert(if responses {
                OpenaiResponses
            } else {
                OpenaiChat
            });
        }
        if anthropic.is_some() {
            live.insert(AnthropicMessages);
        }
    }

    let mut seen: IndexMap<String, Seen> = IndexMap::new();
    for (scan, protocol) in [
        (openai, OpenaiChat),
        (anthropic, AnthropicMessages),
        (gemini, Gemini),
    ] {
        for raw in scan.into_iter().flat_map(|scan| scan.items) {
            let Some(mut item) = listed(raw, protocol) else {
                continue;
            };
            // A Gemini id is its resource name, whatever else the entry calls itself.
            if protocol == Gemini {
                let Some(name) = item.raw.get("name").and_then(Value::as_str) else {
                    continue;
                };
                item.id = name.strip_prefix("models/").unwrap_or(name).to_owned();
            }
            match seen.get_mut(&item.id.trim().to_lowercase()) {
                Some(existing) => {
                    existing.sources.insert(protocol);
                    existing.model = overlay(&item.model, &existing.model);
                }
                None => {
                    let key = item.id.trim().to_lowercase();
                    let entry = Seen {
                        id: item.id,
                        raw: item.raw,
                        model: item.model,
                        sources: IndexSet::from([protocol]),
                    };
                    seen.insert(key, entry);
                }
            }
        }
    }
    if seen.is_empty() {
        let message = format!("cannot read models from {base}: no compatible chat models found");
        return Err(Error::new(codes::PROVIDER_FAILED, message));
    }

    let mut counts: IndexMap<Protocol, usize> = IndexMap::new();
    let entries: Vec<AutoEntry> = seen
        .into_values()
        .map(|item| {
            let protocol = choose_protocol(&item, &live, hint);
            *counts.entry(protocol).or_default() += 1;
            AutoEntry {
                id: item.id,
                model: item.model,
                protocol,
            }
        })
        .collect();
    let priority: Vec<Protocol> = hint
        .into_iter()
        .chain([OpenaiChat, AnthropicMessages, OpenaiResponses, Gemini])
        .collect();
    let rank = |protocol: &Protocol| priority.iter().position(|p| p == protocol);
    let primary = counts
        .iter()
        .min_by(|a, b| b.1.cmp(a.1).then_with(|| rank(a.0).cmp(&rank(b.0))))
        .map_or(OpenaiChat, |(protocol, _)| *protocol);
    let base_for = |protocol| match protocol {
        AnthropicMessages => anthropic_base.clone(),
        Gemini => gemini_base.clone(),
        _ => openai_base.clone(),
    };
    let detected: Vec<Protocol> = counts.keys().copied().collect();
    let protocol_base_urls = (detected.len() > 1).then(|| {
        let mut urls = ProtocolBaseUrls::default();
        for &protocol in &detected {
            set_url(&mut urls, protocol, base_for(protocol));
        }
        urls
    });
    Ok(AutoOutput {
        protocol: primary,
        base_url: base_for(primary),
        protocol_base_urls,
        detected_protocols: detected,
        entries,
    })
}
