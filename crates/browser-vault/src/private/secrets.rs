//! Passwords and one-time codes that this process has used, in all the forms a page or a tool could
//! echo them. `fl_ports::without_used_secrets` takes them out of every request to a model.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use fl_base::json::quote;
use fl_base::strings::encode_uri_component;
use fl_base::utf16;

use super::SHORTEST;

/// Fewer characters could be part of any other data.
const SHORTEST_INNER: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    Code,
}

/// The characters that stay the same wherever the value stands inside longer base64, such as
/// `user:password` in a Basic authorization header: one text for each of the three alignments.
fn inside_base64(bytes: &[u8]) -> impl Iterator<Item = String> {
    let texts = [0usize, 1, 2].map(|shift| {
        let text = STANDARD_NO_PAD.encode([&vec![0; shift], bytes].concat());
        let (start, end) = ((shift * 8).div_ceil(6), (shift + bytes.len()) * 8 / 6);
        text[start..end].to_owned()
    });
    let texts = texts
        .into_iter()
        .filter(|text| text.len() >= SHORTEST_INNER);
    texts.flat_map(|text| [text.replace('+', "-").replace('/', "_"), text])
}

/// The value as it stands in the text of a JSON string.
fn in_json(value: &str) -> String {
    let quoted = quote(value);
    quoted[1..quoted.len() - 1].to_owned()
}

/// `value` in a query string, where a space is a plus.
fn in_query(value: &str) -> String {
    let encoded = encode_uri_component(value).replace("%20", "+");
    let rest = [
        ("!", "%21"),
        ("'", "%27"),
        ("(", "%28"),
        (")", "%29"),
        ("~", "%7E"),
    ];
    rest.iter()
        .fold(encoded, |text, (from, to)| text.replace(from, to))
}

/// Every way one password shows up in what a page or a tool returns.
pub(crate) fn encodings(value: &str) -> Vec<String> {
    let json = in_json(value);
    let bytes = value.as_bytes();
    let mut forms = vec![
        value.to_owned(),
        // Inside JSON that is itself a string of the request.
        in_json(&json),
        json,
        encode_uri_component(value),
        in_query(value),
        STANDARD.encode(bytes),
        STANDARD_NO_PAD.encode(bytes),
        URL_SAFE_NO_PAD.encode(bytes),
    ];
    forms.extend(inside_base64(bytes));
    forms
}

/// A password or one-time code went into a page of `site`: no model request may carry it from now
/// on, and no log for as long as the process lives.
pub fn remember_secret(site: &str, value: &str, kind: SecretKind) {
    if utf16::len(value) < SHORTEST {
        return;
    }
    match kind {
        SecretKind::Password => {
            let token = format!("[[password:{site}]]");
            fl_base::redact::hide_from_models(encodings(value), &token, false);
        }
        // Only digits: inside a longer number it is something else.
        SecretKind::Code => {
            let token = format!("[[code:{site}]]");
            fl_base::redact::hide_from_models(vec![value.to_owned()], &token, true);
        }
    }
    std::mem::forget(fl_base::redact::register_secret(value));
}
