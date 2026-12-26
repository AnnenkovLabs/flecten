//! Keeps credentials out of logs, stored events and the live output. A `Cow` from here is borrowed
//! exactly when nothing had to be masked.

use std::borrow::Cow;
use std::sync::Arc;

use serde_json::Value;

mod assignment;
mod edits;
mod json;
mod known;
mod mask;
mod patterns;
mod secrets;
mod stream;
mod used;

pub use mask::is_sensitive_key;
pub use secrets::{SecretGuard, register_secret};
pub use stream::RedactionStream;
pub use used::{has_used_secrets, hide_from_models, hide_used_secrets, is_word_char};

use mask::{MASK, mask_value};

/// Masks credentials by their format, by the name in front of them and by value.
#[derive(Clone)]
pub struct Redactor {
    secrets: Arc<[String]>,
}

impl Redactor {
    /// Knows the registered secrets of this moment and `known`.
    pub fn new(known: &[String]) -> Self {
        Self {
            secrets: secrets::with(known),
        }
    }

    /// Masks plain text.
    pub fn text<'a>(&self, text: &'a str) -> Cow<'a, str> {
        then(self.known(text), patterns::redact_patterns)
    }

    /// Masks text that may be JSON, such as arguments and outputs of tools. Then keys decide too,
    /// and every byte outside of a masked value stays.
    pub fn string<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let trimmed = crate::strings::trim(text);
        let is_braced = (trimmed.starts_with('{') && trimmed.ends_with('}'))
            || (trimmed.starts_with('[') && trimmed.ends_with(']'));
        if is_braced && json::is_json(trimmed) {
            return json::redact_json(text, self);
        }
        self.text(text)
    }

    /// Masks a value in place. Objects and lists under the name of a credential are masked whole.
    pub fn value(&self, value: &mut Value) {
        match value {
            Value::String(text) => {
                if let Some(masked) = changed(self.string(text)) {
                    *text = masked;
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.value(item)),
            Value::Object(fields) => {
                let mut has_secret_key = false;
                for (key, entry) in fields.iter_mut() {
                    has_secret_key |= changed(self.text(key)).is_some();
                    match entry {
                        Value::String(text) if is_sensitive_key(key) => *text = mask_value(text),
                        Value::Array(_) | Value::Object(_) if is_sensitive_key(key) => {
                            *entry = Value::from(MASK);
                        }
                        entry => self.value(entry),
                    }
                }
                if has_secret_key {
                    let entries = std::mem::take(fields).into_iter();
                    let masked = |(key, entry): (String, Value)| (self.text(&key).into(), entry);
                    *fields = entries.map(masked).collect();
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }

    /// The longest secret goes first: another one can be its beginning.
    fn known<'a>(&self, text: &'a str) -> Cow<'a, str> {
        self.secrets
            .iter()
            .fold(Cow::Borrowed(text), |text, secret| {
                if text.contains(secret.as_str()) {
                    text.replace(secret, MASK).into()
                } else {
                    text
                }
            })
    }
}

/// `Redactor::text` with the registered secrets.
pub fn redact(text: &str) -> Cow<'_, str> {
    Redactor::new(&[]).text(text)
}

/// `Redactor::string` with the registered secrets.
pub fn redact_string(text: &str) -> Cow<'_, str> {
    Redactor::new(&[]).string(text)
}

/// `Redactor::value` with the registered secrets.
pub fn redact_value(value: &mut Value) {
    Redactor::new(&[]).value(value);
}

fn changed(text: Cow<'_, str>) -> Option<String> {
    match text {
        Cow::Owned(text) => Some(text),
        Cow::Borrowed(_) => None,
    }
}

fn then<'a>(text: Cow<'a, str>, step: impl Fn(&str) -> Cow<'_, str>) -> Cow<'a, str> {
    match changed(step(&text)) {
        Some(next) => Cow::Owned(next),
        None => text,
    }
}
