//! Turns whatever a user pasted into a provider base URL.

use std::net::Ipv4Addr;

use crate::check::is_space;
use crate::str_enum;

str_enum!(ProtocolHint {
    OpenaiChat = "openai-chat", OpenaiResponses = "openai-responses",
    AnthropicMessages = "anthropic-messages", Gemini = "gemini",
});
str_enum!(BaseUrlError { Empty = "empty", UnsupportedScheme = "unsupported_scheme", Invalid = "invalid" });

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanedBaseUrl {
    pub base_url: String,
    /// Differs from what was typed.
    pub changed: bool,
    pub hinted_protocol: Option<ProtocolHint>,
}

const ENDPOINT_SUFFIXES: [(&str, Option<ProtocolHint>); 5] = [
    ("/chat/completions", Some(ProtocolHint::OpenaiChat)),
    ("/completions", Some(ProtocolHint::OpenaiChat)),
    ("/responses", Some(ProtocolHint::OpenaiResponses)),
    ("/messages", Some(ProtocolHint::AnthropicMessages)),
    ("/models", None),
];

const WRAP_START: [char; 8] = ['"', '\'', '`', '\u{201c}', '\u{2018}', '<', '(', '['];
const WRAP_END: [char; 11] = [
    '"', '\'', '`', '\u{201d}', '\u{2019}', '>', ')', ']', ',', ';', '}',
];

fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn strip_invisible(text: &str) -> String {
    text.replace(['\u{feff}', '\u{200b}', '\u{200c}', '\u{200d}'], "")
        .replace('\u{a0}', " ")
}

fn unwrap_token(token: &str) -> &str {
    let mut out = trim(token);
    loop {
        let before = out.len();
        out = out.strip_prefix(WRAP_START).map_or(out, trim);
        out = out.strip_suffix(WRAP_END).map_or(out, trim);
        if out.len() == before {
            return out;
        }
    }
}

fn strip_key_prefix(token: &str) -> &str {
    let Some((left, right)) = token.split_once('=') else {
        return token;
    };
    let (left, right) = (trim(left), trim(right));
    if left.is_empty() && token.starts_with('=') || right.is_empty() || left.contains(['/', '.']) {
        return token;
    }
    unwrap_token(right)
}

fn has_scheme_like(token: &str) -> bool {
    let lower = token.to_lowercase();
    ["http://", "https://", "http:/", "https:/", "ttps://"]
        .iter()
        .any(|p| lower.starts_with(p))
}

fn looks_like_host_or_url(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let lower = token.to_lowercase();
    if has_scheme_like(token)
        || ["localhost", "[::1]", "::1"]
            .iter()
            .any(|p| lower.starts_with(p))
    {
        return true;
    }
    !(token.starts_with(['-', '/']) || token.contains('@')) && token.contains(['.', ':'])
}

fn extract_candidate(cleaned: &str) -> &str {
    if let Some(link) = cleaned.find("](")
        && let Some(close) = cleaned[link + 2..].find(')')
        && close > 0
    {
        let inner = unwrap_token(&cleaned[link + 2..link + 2 + close]);
        if looks_like_host_or_url(inner) {
            return inner;
        }
    }
    let tokens: Vec<&str> = cleaned
        .split(is_space)
        .map(|part| strip_key_prefix(unwrap_token(part)))
        .filter(|part| !part.is_empty())
        .collect();
    tokens
        .iter()
        .find(|token| has_scheme_like(token))
        .or_else(|| tokens.iter().find(|token| looks_like_host_or_url(token)))
        .or_else(|| tokens.first())
        .copied()
        .unwrap_or_default()
}

/// Hosts reached over plain HTTP by default. Addresses must be real IPs: "10.example.com" is public.
fn is_local_host(host_with_port: &str) -> bool {
    let lower = host_with_port.to_lowercase();
    let host = if lower.starts_with('[') {
        lower.find(']').map_or("", |end| &lower[..=end])
    } else {
        lower.split(':').next().unwrap_or_default()
    };
    if ["localhost", "[::1]", "::1", "host.docker.internal"].contains(&host)
        || host.ends_with(".local")
        || host.ends_with(".localhost")
    {
        return true;
    }
    host.parse::<Ipv4Addr>()
        .is_ok_and(|ip| ip.is_private() || ip.octets() == [127, 0, 0, 1] || ip.is_unspecified())
}

/// Adds or repairs the scheme; `None` when the text names a scheme that is not HTTP.
fn repair_scheme(candidate: &str) -> Option<String> {
    let lower = candidate.to_ascii_lowercase();
    let from = |at: usize, scheme: &str| Some(format!("{scheme}{}", &candidate[at..]));
    if lower.starts_with("ttps://") {
        return from(7, "https://");
    }
    if lower.starts_with("http:///") {
        return from(8, "http://");
    }
    if lower.starts_with("https:///") {
        return from(9, "https://");
    }
    if lower.starts_with("http:/") && !lower.starts_with("http://") {
        return from(6, "http://");
    }
    if lower.starts_with("https:/") && !lower.starts_with("https://") {
        return from(7, "https://");
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(candidate.to_owned());
    }
    if candidate.find("://").is_some_and(|at| at > 0) {
        return None;
    }
    if !candidate.contains('/') && !candidate.starts_with('[') {
        let mut parts = candidate.split(':');
        if let (Some(prefix), Some(rest)) = (parts.next(), parts.next())
            && !rest.is_empty()
            && !rest.bytes().all(|b| b.is_ascii_digit())
            && prefix.starts_with(|c: char| c.is_ascii_alphabetic())
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
        {
            return None;
        }
    }
    let (host, path) = candidate.split_at(candidate.find('/').unwrap_or(candidate.len()));
    let host = match host.strip_prefix("::1") {
        Some(rest) => format!("[::1]{rest}"),
        None => host.to_owned(),
    };
    let scheme = if is_local_host(&host) {
        "http://"
    } else {
        "https://"
    };
    Some(format!("{scheme}{host}{path}"))
}

fn ends_with_ignore_case(text: &str, suffix: &str) -> bool {
    let (text, suffix) = (text.as_bytes(), suffix.as_bytes());
    text.len() >= suffix.len() && text[text.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

fn clean_path(pathname: &str) -> (String, Option<ProtocolHint>) {
    let mut segments: Vec<&str> = Vec::new();
    for segment in pathname.split('/').filter(|s| !s.is_empty()) {
        let version = ["v1", "v1beta", "v1alpha", "api"]
            .iter()
            .any(|v| segment.eq_ignore_ascii_case(v));
        if version
            && segments
                .last()
                .is_some_and(|prev| prev.eq_ignore_ascii_case(segment))
        {
            continue;
        }
        segments.push(segment);
    }
    let mut hint = None;
    if let Some(models) = segments
        .iter()
        .rposition(|s| s.eq_ignore_ascii_case("models"))
        && models + 1 < segments.len()
    {
        let after = segments[models + 1..].join("/");
        if [":streamGenerateContent", ":generateContent", ":countTokens"]
            .iter()
            .any(|a| after.contains(a))
        {
            hint = Some(ProtocolHint::Gemini);
            segments.truncate(models);
        }
    }
    let mut path: String = segments.iter().flat_map(|s| ["/", s]).collect();
    while let Some(&(suffix, found)) = ENDPOINT_SUFFIXES
        .iter()
        .find(|(suffix, _)| ends_with_ignore_case(&path, suffix))
    {
        hint = hint.or(found);
        path.truncate(path.len() - suffix.len());
    }
    if hint.is_none()
        && (ends_with_ignore_case(&path, "/v1beta") || ends_with_ignore_case(&path, "/v1alpha"))
    {
        hint = Some(ProtocolHint::Gemini);
    }
    (path, hint)
}

/// Extracts and normalizes a pasted provider URL: curl commands, quoted snippets, schemeless
/// domains, typos, doubled versions, query strings and full endpoint paths.
pub fn clean_provider_base_url(raw: &str) -> Result<CleanedBaseUrl, BaseUrlError> {
    let stripped = strip_invisible(raw);
    let trimmed = trim(&stripped);
    if trimmed.is_empty() {
        return Err(BaseUrlError::Empty);
    }
    let candidate = extract_candidate(trimmed);
    if candidate.is_empty() {
        return Err(BaseUrlError::Invalid);
    }
    let repaired = repair_scheme(candidate).ok_or(BaseUrlError::UnsupportedScheme)?;
    let parsed = url::Url::parse(&repaired).map_err(|_| BaseUrlError::Invalid)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(BaseUrlError::UnsupportedScheme);
    }
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or(BaseUrlError::Invalid)?;
    if !host.contains('.')
        && host != "localhost"
        && !host.starts_with('[')
        && parsed.port().is_none()
    {
        return Err(BaseUrlError::Invalid);
    }
    let (path, hinted_protocol) = clean_path(parsed.path());
    let port = parsed.port().map_or_else(String::new, |p| format!(":{p}"));
    let base_url = format!("{}://{host}{port}{path}", parsed.scheme());
    Ok(CleanedBaseUrl {
        changed: base_url != trimmed,
        base_url,
        hinted_protocol,
    })
}
