//! One page over HTTP, with its redirects and the size limit.

use std::sync::Arc;
use std::time::Duration;

use fl_base::Abort;
use fl_ports::SandboxPolicy;
use reqwest::Response;
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION, USER_AGENT as AGENT};
use serde_json::{Value, json};

use crate::charset;
use crate::client::{USER_AGENT, describe, page_client};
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
    loop {
        let target = check_target(current, sandbox.as_deref(), hop).await?;
        let client = page_client(target.pinned.as_ref()).map_err(transient)?;
        let accept = "text/html,application/xhtml+xml,text/plain,application/json;q=0.9,*/*;q=0.5";
        let request = client
            .get(target.url.clone())
            .header(AGENT, USER_AGENT)
            .header(ACCEPT, accept);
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
            hop += 1;
            continue;
        }
        if !status.is_success() {
            let reason = status.canonical_reason().unwrap_or_default();
            return Err(Failure::new(
                format!("HTTP {} {reason} for {current}", status.as_u16()),
                json!({ "status": status.as_u16() }),
            ));
        }
        let content_type = response.headers().get(CONTENT_TYPE);
        let content_type = content_type.map_or_else(String::new, |v| {
            String::from_utf8_lossy(v.as_bytes()).into()
        });
        if unsupported(&content_type) {
            return Err(client_error(format!(
                "Unsupported content type {content_type} for {current}"
            )));
        }
        let mut final_url = response.url().clone();
        final_url.set_fragment(None);
        let (bytes, truncated) = read_capped(response).await?;
        return Ok(Fetched {
            url: final_url.into(),
            status: status.as_u16(),
            body: charset::decode(&bytes, &content_type),
            content_type,
            truncated,
        });
    }
}

async fn read_capped(mut response: Response) -> Result<(Vec<u8>, bool), Failure> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| transient(describe(error)))?
    {
        let room = MAX_BYTES - bytes.len();
        if chunk.len() > room {
            bytes.extend_from_slice(&chunk[..room]);
            return Ok((bytes, true));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((bytes, false))
}

fn unsupported(content_type: &str) -> bool {
    let kind = content_type.to_ascii_lowercase();
    ["image/", "audio/", "video/"]
        .iter()
        .any(|prefix| kind.starts_with(prefix))
        || kind.contains("application/pdf")
        || kind.contains("application/octet-stream")
}
