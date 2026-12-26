use std::borrow::Cow;

use serde::de::IgnoredAny;

use super::edits::Edits;
use super::mask::{MASK, is_sensitive_key, mask_value};
use super::{Redactor, changed};
use crate::json::{parse_as, quote};

pub(super) fn is_json(text: &str) -> bool {
    serde_json::from_str::<IgnoredAny>(text).is_ok()
}

/// Masks the strings of a valid JSON text where they stand. Numbers, spacing and everything else
/// keep their bytes. A string that is JSON itself is masked the same way.
pub(super) fn redact_json<'a>(json: &'a str, redactor: &Redactor) -> Cow<'a, str> {
    let bytes = json.as_bytes();
    let mut edits = Edits::new(json);
    let mut at = 0;
    while let Some(found) = json[at..].find('"') {
        let start = at + found;
        at = string_end(bytes, start);
        let text = decode(&json[start..at]);
        let colon = skip_space(bytes, at);
        if bytes.get(colon) != Some(&b':') {
            if let Some(masked) = changed(redactor.string(&text)) {
                edits.replace(start..at, &quote(&masked));
            }
            continue;
        }
        if let Some(masked) = changed(redactor.text(&text)) {
            edits.replace(start..at, &quote(&masked));
        }
        if !is_sensitive_key(&text) {
            continue;
        }
        let value = skip_space(bytes, colon + 1);
        match bytes.get(value) {
            Some(b'"') => {
                at = string_end(bytes, value);
                let secret = decode(&json[value..at]);
                let masked = mask_value(&secret);
                if masked != secret {
                    edits.replace(value..at, &quote(&masked));
                }
            }
            Some(b'{' | b'[') => {
                at = container_end(bytes, value);
                edits.replace(value..at, &quote(MASK));
            }
            _ => at = value,
        }
    }
    edits.finish()
}

fn decode(literal: &str) -> Cow<'_, str> {
    if literal.contains('\\') {
        parse_as::<String>(literal).unwrap_or_default().into()
    } else {
        literal[1..literal.len() - 1].into()
    }
}

/// The index after the closing quote of the string that starts at `start`.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

fn container_end(bytes: &[u8], start: usize) -> usize {
    let mut depth = 0usize;
    let mut at = start;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                at = string_end(bytes, at);
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth == 1 => return at + 1,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    bytes.len()
}

fn skip_space(bytes: &[u8], from: usize) -> usize {
    let is_space = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r');
    bytes[from..]
        .iter()
        .position(|byte| !is_space(byte))
        .map_or(bytes.len(), |at| from + at)
}
