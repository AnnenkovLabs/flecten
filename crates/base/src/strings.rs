//! Small text helpers and the order of names.

use std::borrow::Cow;

mod collate;
mod decoder;

pub use collate::locale_compare;
pub use decoder::Utf8Decoder;

/// What JavaScript calls white space, which other programs of the product trim by.
pub fn is_space(char: char) -> bool {
    (char.is_whitespace() && char != '\u{85}') || char == '\u{feff}'
}

/// `text` without white space at both ends, as `is_space` defines it.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Text as UTF-8, with U+FFFD for bytes that are not.
pub fn lossy(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

pub fn trim_trailing_slashes(value: &str) -> &str {
    value.trim_end_matches('/')
}

/// One or more ASCII digits.
pub fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Four dot-separated groups of digits, like 127.0.0.1.
pub fn is_ipv4(host: &str) -> bool {
    host.split('.').count() == 4 && host.split('.').all(is_digits)
}

/// `text` as one part of an address, as `encodeURIComponent` writes it.
pub fn encode_uri_component(text: &str) -> String {
    let encode = |byte: &u8| {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(byte) {
            char::from(*byte).to_string()
        } else {
            format!("%{byte:02X}")
        }
    };
    text.as_bytes().iter().map(encode).collect()
}

/// Lowercase letters and digits only: `GPT-4.1 mini` becomes `gpt41mini`.
pub fn alphanumeric_lower(value: &str) -> String {
    lower_ascii(value)
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// Lowercase words joined by single dashes: `My Provider (EU)` becomes `my-provider-eu`.
pub fn dash_slug(value: &str) -> String {
    let mut slug = String::with_capacity(value.len());
    let mut gap = false;
    for char in lower_ascii(value) {
        if !char.is_ascii_alphanumeric() {
            gap = true;
            continue;
        }
        if gap && !slug.is_empty() {
            slug.push('-');
        }
        slug.push(char);
        gap = false;
    }
    slug
}

fn lower_ascii(value: &str) -> impl Iterator<Item = char> {
    value.chars().flat_map(char::to_lowercase)
}

/// White space runs as single spaces, trimmed: one readable line for previews and catalogs.
pub fn one_line(value: &str) -> String {
    let mut line = String::with_capacity(value.len());
    for word in value.split(is_space).filter(|word| !word.is_empty()) {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    line
}

/// The longest text that fits when texts of these lengths share `space`: short ones stay whole and
/// only the longest give way, all to the same length. Nothing when all of them fit.
pub fn shared_limit(lengths: &[usize], space: usize) -> Option<usize> {
    let mut sorted = lengths.to_vec();
    sorted.sort_unstable();
    let mut remaining = space;
    for (index, length) in sorted.iter().enumerate() {
        let share = remaining / (sorted.len() - index);
        if *length > share {
            return Some(share);
        }
        remaining -= length;
    }
    None
}

/// `text` with every `{{name}}` of `values` filled in, in one pass: a value is never read again.
pub fn fill<'a>(text: &'a str, values: &[(&str, &str)]) -> Cow<'a, str> {
    let mut output = String::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        let value = after.find("}}").and_then(|close| {
            let name = after[..close].trim();
            let value = values.iter().find(|(key, _)| *key == name)?.1;
            Some((value, open + 2 + close + 2))
        });
        let (value, next) = value.unwrap_or(("{{", open + 2));
        output.push_str(&rest[..open]);
        output.push_str(value);
        rest = &rest[next..];
    }
    if output.is_empty() && rest.len() == text.len() {
        return Cow::Borrowed(text);
    }
    output.push_str(rest);
    Cow::Owned(output)
}
