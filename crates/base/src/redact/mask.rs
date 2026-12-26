use crate::strings::trim;
use crate::utf16;

pub(super) const MASK: &str = "[redacted]";
pub(super) const PEM_MASK: &str = "[redacted:pem]";

const STEMS: [&str; 8] = [
    "authorization",
    "apikey",
    "token",
    "secret",
    "password",
    "passwd",
    "cookie",
    "privatekey",
];

/// Whether a field with this name holds a credential: `x-api-key` does, `max_tokens` does not.
pub fn is_sensitive_key(key: &str) -> bool {
    let bytes = key.bytes().filter(u8::is_ascii_alphanumeric);
    is_sensitive_name(
        &bytes
            .map(|byte| char::from(byte.to_ascii_lowercase()))
            .collect::<String>(),
    )
}

/// `is_sensitive_key` for lowercase letters and digits only.
pub(super) fn is_sensitive_name(name: &str) -> bool {
    STEMS.iter().any(|stem| name.ends_with(stem))
        || (name.ends_with("key") && name.contains("secret"))
}

/// Keeps four characters at each end of a long token, so people can tell which one it was.
pub(super) fn mask_token(value: &str) -> String {
    let text = trim(value);
    if text.is_empty() {
        return value.to_owned();
    }
    if is_masked(text) {
        return text.to_owned();
    }
    if utf16::len(text) <= 16 {
        return MASK.to_owned();
    }
    format!(
        "[redacted:{}…{}]",
        utf16::head(text, 4),
        utf16::tail(text, 4)
    )
}

/// `mask_token` that keeps the scheme of an `Authorization` header.
pub(super) fn mask_value(value: &str) -> String {
    if is_masked(value) {
        return value.to_owned();
    }
    match scheme(value) {
        Some((scheme, token)) => format!("{scheme} {}", mask_token(token)),
        None => mask_token(value),
    }
}

fn is_masked(text: &str) -> bool {
    let inner = text
        .strip_prefix("[redacted")
        .and_then(|rest| rest.strip_suffix(']'));
    inner.is_some_and(|rest| rest.is_empty() || (rest.starts_with(':') && !rest.contains(']')))
}

fn scheme(value: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = value.split_once(crate::strings::is_space)?;
    let token = trim(rest);
    let is_known = ["Bearer", "Basic", "Token"]
        .iter()
        .any(|known| scheme.eq_ignore_ascii_case(known));
    let is_one_line = !token.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
    (is_known && is_one_line && !token.is_empty()).then_some((scheme, token))
}
