//! One request to a search provider.

use std::time::Duration;

use fl_base::redact::Redactor;
use fl_ports::ToolContext;
use reqwest::Method;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;
use url::Url;

use super::provider::Provider;
use crate::client::{describe, search_client};

/// What an adapter sends. The headers of the settings are added last and win.
pub(super) struct Call {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Value>,
}

impl Call {
    pub(super) fn get(url: String) -> Self {
        Self {
            url,
            headers: vec![("accept", "application/json".into())],
            body: None,
        }
    }

    pub(super) fn post(url: String, body: Value) -> Self {
        let headers = vec![("content-type", "application/json".into())];
        Self {
            url,
            headers,
            body: Some(body),
        }
    }

    pub(super) fn header(mut self, name: &'static str, value: String) -> Self {
        self.headers.push((name, value));
        self
    }
}

/// `base` with parameters that replace those of the same name.
pub(super) fn with_query(base: &str, pairs: &[(&str, String)]) -> Result<String, String> {
    let mut url = Url::parse(base).map_err(|_| format!("Invalid URL: {base}"))?;
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(name, _)| !pairs.iter().any(|(new, _)| new == name))
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    let mut query = url.query_pairs_mut();
    query
        .clear()
        .extend_pairs(kept)
        .extend_pairs(pairs.iter().map(|(n, v)| (*n, v.as_str())));
    drop(query);
    Ok(url.into())
}

fn check_network(url: &str, context: &ToolContext) -> Result<Url, String> {
    let parsed = Url::parse(url).map_err(|_| format!("Invalid URL: {url}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!("Unsupported URL protocol: {}:", parsed.scheme()));
    }
    if let Some(sandbox) = context.current_boundary().sandbox {
        let host = parsed.host_str().unwrap_or_default();
        let decision = sandbox.check_network(host);
        if !decision.allowed {
            let reason = decision.reason;
            return Err(format!("Network access denied for \"{host}\": {reason}"));
        }
    }
    Ok(parsed)
}

fn headers(call: &Call, provider: &Provider<'_>) -> Result<HeaderMap, String> {
    let own = call
        .headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()));
    let configured = provider.entry.headers.iter();
    let mut map = HeaderMap::new();
    for (name, value) in own.chain(configured.map(|(n, v)| (n.as_str(), v.as_str()))) {
        let invalid = || format!("Invalid HTTP header: {name}");
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
        map.insert(name, HeaderValue::from_str(value).map_err(|_| invalid())?);
    }
    Ok(map)
}

/// The text of a successful answer. Errors never show the key or another secret of the session.
pub(super) async fn send(
    call: Call,
    provider: &Provider<'_>,
    key: Option<&str>,
    timeout: Duration,
    context: &ToolContext,
) -> Result<String, String> {
    let url = check_network(&call.url, context)?;
    let secrets: Vec<String> = context
        .secrets
        .iter()
        .map(String::as_str)
        .chain(key)
        .filter(|secret| secret.len() >= 4)
        .map(str::to_owned)
        .collect();
    let redact = |text: &str| Redactor::new(&secrets).string(text).into_owned();
    let headers = headers(&call, provider)?;
    let client = search_client(provider.entry.proxy.as_deref()).map_err(|e| redact(&e))?;
    let method = if call.body.is_some() {
        Method::POST
    } else {
        Method::GET
    };
    let mut request = client.request(method, url).headers(headers);
    if let Some(body) = &call.body {
        request = request.body(fl_base::json::stringify(body));
    }
    let work = async {
        let response = request.send().await.map_err(describe)?;
        let status = response.status();
        let text = response.text().await.map_err(describe)?;
        if status.is_success() {
            return Ok(text);
        }
        let head = fl_base::utf16::head(&text, 300);
        let detail = redact(head.trim());
        let detail = if detail.is_empty() {
            detail
        } else {
            format!(": {detail}")
        };
        let reason = status.canonical_reason().unwrap_or_default();
        Err(format!("HTTP {} {reason}{detail}", status.as_u16()))
    };
    tokio::select! {
        biased;
        _ = context.signal.cancelled() => Err("Search aborted".into()),
        done = tokio::time::timeout(timeout, work) => match done {
            Ok(answer) => answer.map_err(|error| redact(&error)),
            Err(_) => Err(format!("Search timed out after {}s", (timeout.as_millis() + 500) / 1000)),
        },
    }
}
