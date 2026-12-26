//! Finds credentials in a text: assignments, headers, addresses and published token formats. It
//! does not judge what the text is about.

use fl_base::redact::is_sensitive_key;
use fl_base::strings::{is_space, trim};
use fl_base::utf16;
use url::Url;

use super::formats::{private_keys, tokens};

/// How a tag that stands for a secret starts.
pub(super) const TAG_START: &str = "[[secret_";

/// The credentials in `text`, each once.
pub(super) fn scan_secrets(text: &str) -> Vec<String> {
    let mut found: Vec<String> = private_keys(text).into_iter().map(str::to_owned).collect();
    add_assignments(text, &mut found);
    add_headers(text, &mut found);
    add_addresses(text, &mut found);
    found.extend(tokens(text).into_iter().map(str::to_owned));
    let mut seen = std::collections::HashSet::new();
    // What holds a tag already was protected before; a tag inside a tag could not be put back.
    found.retain(|value| !value.contains(TAG_START) && seen.insert(value.clone()));
    found
}

/// The credential after a scheme: `Bearer abc` holds `abc`.
pub(super) fn without_scheme(value: &str) -> &str {
    match value.split_once(' ') {
        Some((scheme, rest))
            if ["bearer", "basic", "token"].contains(&scheme.to_lowercase().as_str()) =>
        {
            trim(rest)
        }
        _ => value,
    }
}

fn is_long_enough(value: &str) -> bool {
    utf16::len(value) >= 4 && !value.starts_with("[redacted")
}

/// `KEY=value`, `key: "value"` and the like with a sensitive name.
fn add_assignments(text: &str, found: &mut Vec<String>) {
    let mut from = 0;
    while let Some(at) = text[from..].find(['=', ':']).map(|at| from + at) {
        from = at + 1;
        if !is_sensitive_key(name_before(&text[..at])) {
            continue;
        }
        let rest = text[from..].trim_start_matches([' ', '\t']);
        let quote = rest
            .chars()
            .next()
            .filter(|char| matches!(char, '"' | '\'' | '`'));
        let value = match quote {
            Some(quote) => {
                let value = quoted(&rest[1..], quote);
                from = text.len() - rest.len() + 1 + value.len();
                value
            }
            None => {
                let line = rest
                    .split(['\r', '\n', ',', ';', '}'])
                    .next()
                    .unwrap_or_default();
                line.split(" #")
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches(is_space)
            }
        };
        let value = without_scheme(value);
        if is_long_enough(value) {
            found.push(value.to_owned());
        }
    }
}

/// The name that ends `text`, which may be quoted.
fn name_before(text: &str) -> &str {
    let text = text.trim_end_matches(is_space);
    let text = text.strip_suffix(['"', '\'']).unwrap_or(text);
    let name =
        text.trim_end_matches(|char: char| char.is_ascii_alphanumeric() || "_.-".contains(char));
    &text[name.len()..]
}

/// The text up to the closing quote, or all of it.
fn quoted(text: &str, quote: char) -> &str {
    let mut chars = text.char_indices();
    while let Some((at, char)) = chars.next() {
        if char == '\\' {
            chars.next();
        } else if char == quote {
            return &text[..at];
        }
    }
    text
}

/// `Bearer value` and `Basic value` anywhere.
fn add_headers(text: &str, found: &mut Vec<String>) {
    let mut rest = text;
    while let Some(start) = rest.find(|char: char| char.is_ascii_alphanumeric()) {
        rest = &rest[start..];
        let after = rest.trim_start_matches(|char: char| char.is_ascii_alphanumeric());
        let scheme = rest[..rest.len() - after.len()].to_lowercase();
        rest = after;
        if !matches!(scheme.as_str(), "bearer" | "basic") || !after.starts_with(is_space) {
            continue;
        }
        let value = after.trim_start_matches(is_space);
        rest = value.trim_start_matches(|char: char| {
            char.is_ascii_alphanumeric() || "-._~+/=".contains(char)
        });
        let value = &value[..value.len() - rest.len()];
        if is_long_enough(value) {
            found.push(value.to_owned());
        }
    }
}

/// Passwords and sensitive parameters in addresses.
fn add_addresses(text: &str, found: &mut Vec<String>) {
    let mut rest = text;
    while let Some(marker) = rest.find("://") {
        let scheme = rest[..marker]
            .trim_end_matches(|char: char| char.is_ascii_alphanumeric() || "+-.".contains(char));
        let address = &rest[scheme.len()..];
        let body = marker - scheme.len() + 3;
        let ends = |char: char| is_space(char) || "\"'`<>".contains(char);
        let end = address[body..]
            .find(ends)
            .map_or(address.len(), |end| body + end);
        rest = &address[end..];
        // Prose and incomplete addresses are no credentials.
        let Ok(url) = Url::parse(&address[..end]) else {
            continue;
        };
        if let Some(password) = url.password().filter(|password| is_long_enough(password)) {
            found.push(password.to_owned());
            found.push(percent_decode(password));
            if !url.username().is_empty() {
                found.push(format!("{}:{password}", url.username()));
            }
        }
        for (name, value) in url.query_pairs() {
            if is_sensitive_key(&name) && is_long_enough(&value) {
                found.push(value.into_owned());
            }
        }
    }
}

/// `text` with its `%` escapes read; what is no escape stays as it is.
fn percent_decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let digit = |at: usize| {
            after
                .get(at)
                .and_then(|byte| char::from(*byte).to_digit(16))
        };
        match (first, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high * 16 + low) as u8);
                rest = &after[2..];
            }
            _ => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    fl_base::strings::lossy(bytes)
}
