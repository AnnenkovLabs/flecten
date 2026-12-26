//! Request headers, and keeping their secrets out of errors.

use fl_base::Result;
use fl_base::redact::redact;
use fl_base::strings::trim;
use fl_base::utf16;
use indexmap::IndexMap;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};

use super::invalid;
use crate::error::TransportReason;

/// The part of an answer that an error shows, in UTF-16 units.
const BODY_LIMIT: usize = 2000;

/// Whether the value of this header is a credential.
pub fn is_secret_header(name: &str) -> bool {
    matches!(
        trim(name).to_ascii_lowercase().as_str(),
        "authorization"
            | "x-api-key"
            | "x-goog-api-key"
            | "api-key"
            | "proxy-authorization"
            | "cookie"
    )
}

/// Adds headers from the settings. One that is already there is replaced, whatever its case.
pub fn merge_headers(target: &mut HeaderMap, source: &IndexMap<String, String>) -> Result<()> {
    for (name, value) in source {
        let bad = |part: &str| {
            invalid(
                format!("Header \"{name}\" has an invalid {part}."),
                TransportReason::Http,
            )
        };
        let key = HeaderName::from_bytes(name.as_bytes()).map_err(|_| bad("name"))?;
        let mut value =
            HeaderValue::from_bytes(trim(value).as_bytes()).map_err(|_| bad("value"))?;
        // Debug output shows no sensitive values, and HTTP/2 does not index them.
        value.set_sensitive(is_secret_header(name));
        target.insert(key, value);
    }
    Ok(())
}

/// The credentials in `headers`, each also without its scheme (`Bearer`), the longest first.
fn secret_values(headers: &HeaderMap) -> Vec<String> {
    let mut values = Vec::new();
    for (name, value) in headers {
        let value = String::from_utf8_lossy(value.as_bytes());
        let value = trim(&value);
        if value.is_empty() || !is_secret_header(name.as_str()) {
            continue;
        }
        let token = value.split_once(' ').map(|(_, token)| trim(token));
        values.extend(token.filter(|token| !token.is_empty()).map(str::to_owned));
        values.push(value.to_owned());
    }
    values.sort_by_key(|value| std::cmp::Reverse(value.len()));
    values
}

/// The start of a provider's text without the credentials in `headers` and without other secrets.
pub fn sanitize_body(text: &str, headers: &HeaderMap) -> String {
    let mut text = text.to_owned();
    for secret in secret_values(headers) {
        text = text.replace(&secret, "[redacted]");
    }
    utf16::head(&redact(&text), BODY_LIMIT).to_owned()
}
