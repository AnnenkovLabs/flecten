//! Published formats of credentials. They are looked for only in what goes to a model provider.

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde_json::Value;

/// How a token starts, the least length of its rest and what the rest holds besides letters and
/// digits.
const PREFIXES: [(&str, usize, &str); 26] = [
    ("sk-", 16, "_-"),
    ("ghp_", 20, ""),
    ("gho_", 20, ""),
    ("ghu_", 20, ""),
    ("ghs_", 20, ""),
    ("ghr_", 20, ""),
    ("github_pat_", 20, "_"),
    ("AIza", 35, "_-"),
    ("xoxb-", 16, "-"),
    ("xoxp-", 16, "-"),
    ("xoxa-", 16, "-"),
    ("xoxr-", 16, "-"),
    ("xapp-", 16, "-"),
    ("sk_live_", 16, ""),
    ("sk_test_", 16, ""),
    ("rk_live_", 16, ""),
    ("rk_test_", 16, ""),
    ("npm_", 20, ""),
    ("pypi-", 20, "_-"),
    ("glpat-", 20, "_-"),
    ("hf_", 20, ""),
    ("dop_v1_", 32, ""),
    ("dapi", 32, ""),
    ("lin_api_", 20, ""),
    ("sq0atp-", 20, "_-"),
    ("sq0csp-", 20, "_-"),
];
const AWS_PREFIXES: [&str; 8] = [
    "AKIA", "ASIA", "AIDA", "AROA", "AIPA", "ANPA", "ANVA", "ASCA",
];
const PEM_KINDS: [&str; 6] = ["", "RSA ", "EC ", "DSA ", "OPENSSH ", "ENCRYPTED "];

fn is_made_of(value: &str, extra: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || extra.contains(char))
}

/// Whether both readable parts of a JSON web token are JSON objects and the first names an
/// algorithm.
fn is_jwt(value: &str) -> bool {
    let segments: Vec<&str> = value.split('.').collect();
    let [header, payload, _] = segments[..] else {
        return false;
    };
    let config = GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true);
    let base64 = GeneralPurpose::new(&base64::alphabet::URL_SAFE, config);
    let read = |part: &str| serde_json::from_slice::<Value>(&base64.decode(part).ok()?).ok();
    segments.iter().all(|part| is_made_of(part, "_-"))
        && read(header).is_some_and(|header| header.get("alg").is_some_and(Value::is_string))
        && read(payload).is_some_and(|payload| payload.is_object() || payload.is_array())
}

fn is_token(value: &str) -> bool {
    let has_prefix = PREFIXES.iter().any(|(prefix, least, extra)| {
        value
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.len() >= *least && is_made_of(rest, extra))
    });
    let is_aws = value.len() == 20
        && AWS_PREFIXES.iter().any(|prefix| value.starts_with(prefix))
        && value
            .chars()
            .all(|char| char.is_ascii_uppercase() || char.is_ascii_digit());
    let is_sendgrid = value.strip_prefix("SG.").is_some_and(|rest| {
        rest.split('.').count() == 2
            && rest
                .split('.')
                .all(|part| part.len() >= 16 && is_made_of(part, "_-"))
    });
    has_prefix || is_aws || is_sendgrid || (value.starts_with("eyJ") && is_jwt(value))
}

/// Private keys in PEM form, also one that was cut off.
pub(super) fn private_keys(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for kind in PEM_KINDS {
        let begin = format!("-----BEGIN {kind}PRIVATE KEY-----");
        let end = format!("-----END {kind}PRIVATE KEY-----");
        let mut rest = text;
        while let Some(start) = rest.find(&begin) {
            let body = start + begin.len();
            let finish = rest[body..]
                .find(&end)
                .map_or(rest.len(), |close| body + close + end.len());
            found.push(&rest[start..finish]);
            rest = &rest[finish..];
        }
    }
    found
}

/// Tokens of the published formats.
pub(super) fn tokens(text: &str) -> Vec<&str> {
    let words = text.split(|char: char| !char.is_ascii_alphanumeric() && !"_-.".contains(char));
    words
        .map(|word| word.trim_end_matches('.'))
        .filter(|word| is_token(word))
        .collect()
}
