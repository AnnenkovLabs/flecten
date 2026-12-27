//! One request to a search provider.

use std::time::Duration;

use fl_base::error::{Code, Retry, codes};
use fl_base::redact::Redactor;
use fl_base::{Error, Result};
use fl_ports::ToolContext;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, StatusCode};
use serde_json::Value;
use url::Url;

use super::provider::Provider;
use crate::client::{describe, read_capped, retry_after, search_client};

/// An answer that is no search result: a bot check, a login page, a changed API.
const UNRECOGNIZED: Code = Code::new("unrecognized_search_response");
/// Room for the page texts of 20 results.
const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn unrecognized(what: &str) -> Error {
    let message = format!("The search service answered with {what} instead of results");
    Error::new(UNRECOGNIZED, message)
}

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
pub(super) fn with_query(base: &str, pairs: &[(&str, String)]) -> Result<String> {
    let mut url = Url::parse(base).map_err(|_| Error::invalid(format!("Invalid URL: {base}")))?;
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

fn check_network(url: &str, context: &ToolContext) -> Result<Url> {
    let parsed = Url::parse(url).map_err(|_| Error::invalid(format!("Invalid URL: {url}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(Error::invalid(format!(
            "Unsupported URL protocol: {}:",
            parsed.scheme()
        )));
    }
    if let Some(sandbox) = context.current_boundary().sandbox {
        let host = parsed.host_str().unwrap_or_default();
        let decision = sandbox.check_network(host);
        if !decision.allowed {
            let reason = decision.reason;
            return Err(Error::new(
                codes::PERMISSION_DENIED,
                format!("Network access denied for \"{host}\": {reason}"),
            ));
        }
    }
    Ok(parsed)
}

fn headers(call: &Call, provider: &Provider<'_>) -> Result<HeaderMap> {
    let own = call
        .headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()));
    let configured = provider.entry.headers.iter();
    let mut map = HeaderMap::new();
    for (name, value) in own.chain(configured.map(|(n, v)| (n.as_str(), v.as_str()))) {
        let invalid = || Error::invalid(format!("Invalid HTTP header: {name}"));
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
        map.insert(name, HeaderValue::from_str(value).map_err(|_| invalid())?);
    }
    Ok(map)
}

/// A request that did not get through, which another attempt may.
fn unreached(message: String) -> Error {
    Error::new(codes::PROVIDER_FAILED, message).with_retry(Retry {
        allowed: true,
        after: None,
    })
}

/// The text of a successful answer. Errors never show the key or another secret of the session.
pub(super) async fn send(
    call: Call,
    provider: &Provider<'_>,
    key: Option<&str>,
    timeout: Duration,
    context: &ToolContext,
) -> Result<String> {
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
    let client = search_client(provider.entry.proxy.as_deref())
        .map_err(|error| Error::new(codes::PROVIDER_FAILED, redact(&error)))?;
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
        let response = request
            .send()
            .await
            .map_err(|error| unreached(describe(error)))?;
        let status = response.status();
        let retry = retry_after(status, response.headers());
        let (bytes, cut) = read_capped(response, MAX_BYTES).await.map_err(unreached)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        // 202 says that nothing was done yet; bot checks answer with it.
        if status.is_success() && status != StatusCode::ACCEPTED {
            return if cut {
                Err(unrecognized("more than 8 MB"))
            } else {
                Ok(text)
            };
        }
        let head = fl_base::utf16::head(&text, 300);
        let detail = redact(head.trim());
        let detail = if detail.is_empty() {
            detail
        } else {
            format!(": {detail}")
        };
        let reason = status.canonical_reason().unwrap_or_default();
        let message = format!("HTTP {} {reason}{detail}", status.as_u16());
        let code = if status == StatusCode::ACCEPTED {
            UNRECOGNIZED
        } else {
            codes::PROVIDER_FAILED
        };
        Err(Error::new(code, message)
            .with_status(status.as_u16())
            .with_retry(retry))
    };
    tokio::select! {
        biased;
        _ = context.signal.cancelled() => Err(Error::new(codes::CANCELLED, "Search aborted")),
        done = tokio::time::timeout(timeout, work) => match done {
            Ok(answer) => answer.map_err(|mut error| {
                error.message = redact(&error.message);
                error
            }),
            Err(_) => Err(Error::new(
                codes::TIMEOUT,
                format!("Search timed out after {}s", (timeout.as_millis() + 500) / 1000),
            )),
        },
    }
}
