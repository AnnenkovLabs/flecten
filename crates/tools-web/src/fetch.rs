//! One page over HTTP, with its redirects and the size limit.

use std::sync::Arc;
use std::time::Duration;

use fl_base::Abort;
use fl_ports::SandboxPolicy;
use reqwest::header::{
    ACCEPT, CONTENT_TYPE, COOKIE, HeaderMap, LOCATION, SET_COOKIE, USER_AGENT as AGENT,
};
use serde_json::{Value, json};
use url::Origin;

use crate::charset;
use crate::client::{USER_AGENT, describe, page_client, read_capped, retry_after};
use crate::guard::check_target;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

pub(crate) struct Failure {
    pub error: String,
    pub data: Value,
}

impl Failure {
    pub(crate) fn new(error: String, data: Value) -> Self {
        Self { error, data }
    }
}

pub(crate) struct Fetched {
    pub url: String,
    pub status: u16,
    pub content_type: String,
    pub body: String,
    pub truncated: bool,
}

pub(crate) async fn fetch_page(
    url: &str,
    sandbox: Option<Arc<dyn SandboxPolicy>>,
    signal: &Abort,
    timeout: Duration,
) -> Result<Fetched, Failure> {
    let mut current = url.to_owned();
    let work = follow(url, &mut current, sandbox);
    let ended = tokio::select! {
        biased;
        _ = signal.cancelled() => None,
        done = tokio::time::timeout(timeout, work) => Some(done),
    };
    match ended {
        Some(Ok(page)) => page,
        Some(Err(_)) => Err(Failure::new(
            format!(
                "Fetch timed out after {}s: {current}",
                (timeout.as_millis() + 500) / 1000
            ),
            json!({ "timedOut": true }),
        )),
        None => Err(Failure::new(
            format!("Fetch aborted: {current}"),
            json!({ "aborted": true }),
        )),
    }
}

fn transient(error: String) -> Failure {
    Failure::new(error, json!({ "errorKind": "transient" }))
}

async fn follow(
    url: &str,
    current: &mut String,
    sandbox: Option<Arc<dyn SandboxPolicy>>,
) -> Result<Fetched, Failure> {
    let mut hop = 0;
    // What the chain was given so far, by the origin that gave it: `name=value`.
    // ponytail: `Domain`, `Path` and expiry are not read; a cookie goes back only to its origin.
    let mut cookies: Vec<(Origin, String)> = Vec::new();
    loop {
        let target = check_target(current, sandbox.as_deref(), hop).await?;
        let client = page_client(target.pinned.as_ref()).map_err(transient)?;
        let accept = "text/html,application/xhtml+xml,text/plain,application/json;q=0.9,*/*;q=0.5";
        let mut request = client
            .get(target.url.clone())
            .header(AGENT, USER_AGENT)
            .header(ACCEPT, accept);
        let origin = target.url.origin();
        if let Some(held) = cookie_header(&cookies, &origin) {
            request = request.header(COOKIE, held);
        }
        let response = request
            .send()
            .await
            .map_err(|error| transient(describe(error)))?;
        let status = response.status();
        let client_error = |message| {
            Failure::new(
                message,
                json!({ "status": status.as_u16(), "errorKind": "client" }),
            )
        };
        if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            let location = response.headers().get(LOCATION);
            let location = location.map(|value| String::from_utf8_lossy(value.as_bytes()));
            let Some(location) = location.filter(|location| !location.is_empty()) else {
                return Err(client_error(format!(
                    "HTTP {} redirect missing Location for {current}",
                    status.as_u16()
                )));
            };
            if hop == MAX_REDIRECTS {
                return Err(client_error(format!(
                    "Too many redirects ({MAX_REDIRECTS}) for {url}"
                )));
            }
            let next = target.url.join(&location);
            *current = next
                .map_err(|_| client_error(format!("Invalid URL: {location}")))?
                .into();
            keep_cookies(&mut cookies, &origin, response.headers());
            hop += 1;
            continue;
        }
        // Bot checks of Cloudflare and AWS name themselves in a header, whatever the status.
        let challenged = response
            .headers()
            .get("cf-mitigated")
            .or_else(|| response.headers().get("x-amzn-waf-action"))
            .is_some_and(|value| value == "challenge");
        if challenged {
            return Err(client_error(format!(
                "A bot check answered instead of the page (HTTP {}) for {current}",
                status.as_u16()
            )));
        }
        if !status.is_success() {
            let reason = status.canonical_reason().unwrap_or_default();
            let mut data = json!({ "status": status.as_u16() });
            if status.as_u16() == 429 || status.is_server_error() {
                let retry = retry_after(status, response.headers());
                data["errorKind"] = if retry.allowed {
                    "transient".into()
                } else {
                    "client".into()
                };
                if let Some(after) = retry.after {
                    data["retryAfterMs"] = json!(after.as_millis() as u64);
                }
            }
            return Err(Failure::new(
                format!("HTTP {} {reason} for {current}", status.as_u16()),
                data,
            ));
        }
        let content_type = response.headers().get(CONTENT_TYPE);
        let content_type = content_type.map_or_else(String::new, |v| {
            String::from_utf8_lossy(v.as_bytes()).into()
        });
        if !textual(&content_type) {
            return Err(client_error(format!(
                "Unsupported content type {content_type} for {current}"
            )));
        }
        let mut final_url = response.url().clone();
        final_url.set_fragment(None);
        let (bytes, truncated) = read_capped(response, MAX_BYTES).await.map_err(transient)?;
        return Ok(Fetched {
            url: final_url.into(),
            status: status.as_u16(),
            body: charset::decode(&bytes, &content_type),
            content_type,
            truncated,
        });
    }
}

/// Adds what a response sets; a cookie of the same name replaces the one held.
fn keep_cookies(cookies: &mut Vec<(Origin, String)>, origin: &Origin, headers: &HeaderMap) {
    for value in headers.get_all(SET_COOKIE) {
        let Ok(value) = value.to_str() else {
            continue;
        };
        let cookie = value.split(';').next().unwrap_or_default().trim();
        let Some((name, _)) = cookie.split_once('=') else {
            continue;
        };
        cookies.retain(|(from, held)| {
            from != origin || held.split_once('=').is_none_or(|(held, _)| held != name)
        });
        cookies.push((origin.clone(), cookie.to_owned()));
    }
}

fn cookie_header(cookies: &[(Origin, String)], origin: &Origin) -> Option<String> {
    let held = cookies.iter().filter(|(from, _)| from == origin);
    let held: Vec<&str> = held.map(|(_, cookie)| cookie.as_str()).collect();
    (!held.is_empty()).then(|| held.join("; "))
}

/// Whether the type is text the model can read. A server that names no type is believed.
fn textual(content_type: &str) -> bool {
    let essence = content_type.split(';').next().unwrap_or_default().trim();
    let essence = essence.to_ascii_lowercase();
    let Some((kind, subtype)) = essence.split_once('/') else {
        return essence.is_empty();
    };
    const APPLICATION: [&str; 9] = [
        "json",
        "xml",
        "javascript",
        "ecmascript",
        "yaml",
        "x-yaml",
        "toml",
        "x-ndjson",
        "x-sh",
    ];
    kind == "text"
        || (kind == "application"
            && (APPLICATION.contains(&subtype)
                || subtype.ends_with("+json")
                || subtype.ends_with("+xml")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cookie_goes_back_to_its_origin_only() {
        let origin = |url: &str| url::Url::parse(url).expect("an address").origin();
        let site = origin("https://a.dev/x");
        let mut cookies = Vec::new();
        let mut headers = HeaderMap::new();
        for value in ["s=1; Path=/; HttpOnly", "t=2", "s=3"] {
            headers.append(SET_COOKIE, value.parse().expect("a header"));
        }
        keep_cookies(&mut cookies, &site, &headers);
        assert_eq!(cookie_header(&cookies, &site).as_deref(), Some("t=2; s=3"));
        assert_eq!(cookie_header(&cookies, &origin("http://a.dev/")), None);
        assert_eq!(cookie_header(&cookies, &origin("https://b.dev/")), None);
    }
}
