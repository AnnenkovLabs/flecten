//! One bounded request for a JSON document.

use std::time::Duration;

use bytes::Bytes;
use fl_base::{Abort, Result, json};
use fl_provider_wire::{HeaderMap, HeaderValue, HttpRequest, ProviderFetch, Redirect};
use serde_json::Value;

pub(crate) enum Reply {
    Json(Value),
    /// The server answered, but not with a usable document.
    Refused {
        status: u16,
        detail: String,
    },
    /// No answer at all.
    Failed(String),
}

async fn answer(
    fetch: &dyn ProviderFetch,
    request: HttpRequest,
    signal: &Abort,
) -> Result<(u16, bool, String)> {
    let response = fetch.send(request, signal).await?;
    let (status, ok) = (response.status, response.is_ok());
    Ok((status, ok, response.text().await?))
}

/// GET, or POST when there is a body.
pub(crate) async fn get_json(
    fetch: &dyn ProviderFetch,
    url: &str,
    headers: &HeaderMap,
    body: Option<String>,
    timeout: Duration,
    signal: &Abort,
) -> Reply {
    let mut request = match body {
        Some(body) => HttpRequest::post(url, Bytes::from(body)),
        None => HttpRequest::get(url),
    };
    request.headers = headers.clone();
    request.redirect = Redirect::SameHost;
    request
        .headers
        .entry("accept")
        .or_insert(HeaderValue::from_static("application/json"));
    let signal = signal.with_timeout(timeout);
    match answer(fetch, request, &signal).await {
        Err(error) => Reply::Failed(error.message),
        Ok((status, false, text)) => Reply::Refused {
            status,
            detail: fl_base::utf16::head(&text, 500).to_owned(),
        },
        Ok((status, true, text)) => match json::parse(&text) {
            Ok(value) => Reply::Json(value),
            Err(_) => Reply::Refused {
                status,
                detail: "response is not JSON".to_owned(),
            },
        },
    }
}
