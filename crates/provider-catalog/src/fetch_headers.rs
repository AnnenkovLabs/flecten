//! The headers that carry a key in each protocol.

use fl_base::{Error, Result};
use fl_config::Protocol;
use fl_provider_wire::{HeaderMap, HeaderValue, merge_headers};
use indexmap::IndexMap;

fn value(text: &str) -> Result<HeaderValue> {
    HeaderValue::from_str(text)
        .map_err(|_| Error::invalid("The API key has characters a header cannot carry."))
}

/// The configured headers plus the key, unless the headers already authorize the request.
pub(crate) fn auth_headers(
    protocol: Protocol,
    api_key: Option<&str>,
    extra: &IndexMap<String, String>,
) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    if protocol == Protocol::AnthropicMessages {
        headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
    }
    merge_headers(&mut headers, extra)?;
    let Some(key) = api_key.filter(|key| !key.is_empty()) else {
        return Ok(headers);
    };
    match protocol {
        Protocol::AnthropicMessages => {
            if !headers.contains_key("x-api-key") && !headers.contains_key("authorization") {
                headers.insert("x-api-key", value(key)?);
            }
        }
        Protocol::Gemini => {
            if !headers.contains_key("x-goog-api-key") {
                headers.insert("x-goog-api-key", value(key)?);
            }
        }
        _ => {
            if !headers.contains_key("authorization") {
                headers.insert("authorization", value(&format!("Bearer {key}"))?);
            }
        }
    }
    Ok(headers)
}
