//! Secrets by the tags that stand for them.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use fl_base::hash::{hex, random_bytes};
use fl_base::json::{JsonObject, quote};
use fl_base::redact::{SecretGuard, is_sensitive_key, register_secret};
use fl_base::strings::encode_uri_component;
use fl_base::{Error, Result, utf16};
use fl_events::ToolResult;
use fl_ports::SecretVault;
use ring::hmac;
use serde_json::Value;

use super::scanner::{TAG_START, scan_secrets, without_scheme};

const TAG_END: &str = "]]";

/// The secrets one provider must not see. Only this process knows the key of the tags and the
/// values behind them, and the values are masked in the logs for as long as the vault lives.
pub struct Vault {
    key: hmac::Key,
    entries: Mutex<Entries>,
}

#[derive(Default)]
struct Entries {
    by_tag: HashMap<String, String>,
    by_value: HashMap<String, String>,
    /// Secrets with their tags, the longest first, so that no secret hides behind a part of it.
    longest_first: Vec<(String, String)>,
    guards: Vec<SecretGuard>,
}

impl Default for Vault {
    fn default() -> Self {
        Self::new()
    }
}

impl Vault {
    pub fn new() -> Self {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &random_bytes::<32>());
        Self {
            key,
            entries: Mutex::default(),
        }
    }

    /// The tag of a secret, which goes in with its usual encodings. Nothing for an empty text and
    /// for one that holds a tag already.
    pub fn register(&self, secret: &str) -> Option<String> {
        if secret.is_empty() || secret.contains(TAG_START) {
            return None;
        }
        let mut entries = self.entries();
        if let Some(tag) = entries.by_value.get(secret) {
            return Some(tag.clone());
        }
        for variant in variants(secret) {
            if entries.by_value.contains_key(&variant) {
                continue;
            }
            let digest = hmac::sign(&self.key, variant.as_bytes());
            let tag = format!("{TAG_START}{}{TAG_END}", hex(digest.as_ref()));
            entries.guards.push(register_secret(&variant));
            entries.by_tag.insert(tag.clone(), variant.clone());
            entries.by_value.insert(variant.clone(), tag.clone());
            let at = entries
                .longest_first
                .partition_point(|(known, _)| known.len() >= variant.len());
            entries.longest_first.insert(at, (variant, tag));
        }
        entries.by_value.get(secret).cloned()
    }

    fn entries(&self) -> MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Registers the credentials in a text.
    pub(super) fn learn(&self, text: &str) {
        for secret in scan_secrets(text) {
            self.register(&secret);
        }
    }

    /// Registers the credentials in a value, also one that only the name of its field tells.
    pub(super) fn learn_value(&self, value: &Value) {
        match value {
            Value::String(text) => self.learn(text),
            Value::Array(items) => items.iter().for_each(|item| self.learn_value(item)),
            Value::Object(fields) => self.learn_fields(fields),
            _ => {}
        }
    }

    pub(super) fn learn_fields(&self, fields: &JsonObject) {
        for (key, value) in fields {
            self.learn(key);
            let text = value
                .as_str()
                .filter(|text| is_sensitive_key(key) && utf16::len(text) >= 4);
            if let Some(text) = text {
                self.register(without_scheme(text));
            }
            self.learn_value(value);
        }
    }

    /// `text` with a tag in place of every known secret.
    pub(super) fn mask(&self, text: &str) -> String {
        mask(&self.entries(), text)
    }

    /// `mask` for every text of a value, names of fields included.
    pub(super) fn mask_value(&self, value: Value) -> Value {
        let entries = self.entries();
        // Two secrets never share a tag, so no two fields fall together.
        let masked = walk(value, &|text| Ok(mask(&entries, text)));
        masked.unwrap_or(Value::Null)
    }

    /// Puts what `reveal` makes of a secret and its tag in place of every tag.
    pub(super) fn reveal(
        &self,
        value: Value,
        reveal: &dyn Fn(&str, &str) -> Result<String>,
    ) -> Result<Value> {
        let entries = self.entries();
        walk(value, &|text| {
            let mut output = String::with_capacity(text.len());
            let mut rest = text;
            while let Some(start) = rest.find(TAG_START) {
                output.push_str(&rest[..start]);
                rest = &rest[start..];
                let end = rest.find(TAG_END);
                let end =
                    end.ok_or_else(|| Error::invalid("Unknown or incomplete provider secret tag"))?;
                let (tag, after) = rest.split_at(end + TAG_END.len());
                let secret = entries.by_tag.get(tag);
                let secret = secret.ok_or_else(|| Error::invalid("Unknown provider secret tag"))?;
                output.push_str(&reveal(secret, tag)?);
                rest = after;
            }
            output.push_str(rest);
            Ok(output)
        })
    }
}

impl SecretVault for Vault {
    fn seed(&self, values: &[String]) {
        for value in values {
            self.register(value);
        }
    }

    fn values(&self) -> Vec<String> {
        self.entries()
            .longest_first
            .iter()
            .map(|(secret, _)| secret.clone())
            .collect()
    }

    fn contains(&self, text: &str) -> bool {
        self.entries()
            .longest_first
            .iter()
            .any(|(secret, _)| text.contains(secret.as_str()))
    }

    fn protect_text(&self, text: &str) -> String {
        self.learn(text);
        self.mask(text)
    }

    fn protect(&self, value: Value) -> Value {
        self.learn_value(&value);
        self.mask_value(value)
    }

    fn protect_result(&self, mut result: ToolResult) -> ToolResult {
        for text in texts_of(&mut result) {
            self.learn(text);
        }
        if let Some(data) = &result.data {
            self.learn_value(data);
        }
        for text in texts_of(&mut result) {
            *text = self.mask(text);
        }
        result.data = result.data.map(|data| self.mask_value(data));
        result
    }

    fn restore(&self, value: Value) -> Value {
        self.try_restore(value.clone()).unwrap_or(value)
    }

    fn try_restore(&self, value: Value) -> Result<Value> {
        self.reveal(value, &|secret, _| Ok(secret.to_owned()))
    }
}

/// Every text of a result that a tool wrote.
fn texts_of(result: &mut ToolResult) -> impl Iterator<Item = &mut String> {
    let fields = [
        Some(&mut result.output),
        result.error.as_mut(),
        result.notice.as_mut(),
        result.trailer.as_mut(),
        result.full_output_path.as_mut(),
        result
            .provenance
            .as_mut()
            .and_then(|from| from.reference.as_mut()),
    ];
    let files = result
        .attachments
        .iter_mut()
        .flatten()
        .filter_map(|file| file.name.as_mut());
    fields.into_iter().flatten().chain(files)
}

/// The forms in which a secret shows up in texts of programs.
fn variants(secret: &str) -> [String; 6] {
    let json = quote(secret);
    let escaped = json[1..json.len() - 1].to_owned();
    let bytes = secret.as_bytes();
    [
        secret.to_owned(),
        escaped,
        encode_uri_component(secret),
        STANDARD.encode(bytes),
        URL_SAFE_NO_PAD.encode(bytes),
        hex(bytes),
    ]
}

fn mask(entries: &Entries, text: &str) -> String {
    let find = |secret: &str, from: usize| text[from..].find(secret).map(|at| from + at);
    // Where each secret of this text comes next, the longest first.
    let mut next: Vec<(usize, &str, &str)> = entries
        .longest_first
        .iter()
        .filter_map(|(secret, tag)| Some((find(secret, 0)?, secret.as_str(), tag.as_str())))
        .collect();
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    while cursor < text.len() {
        next.retain_mut(|(at, secret, _)| {
            if *at < cursor {
                match find(secret, cursor) {
                    Some(found) => *at = found,
                    None => return false,
                }
            }
            true
        });
        let Some((at, secret, tag)) = next.iter().min_by_key(|(at, ..)| *at).copied() else {
            break;
        };
        // A tag of this vault stays whole, even when a short secret is a part of it.
        if let Some(end) = known_tag(entries, text, cursor, at) {
            output.push_str(&text[cursor..end]);
            cursor = end;
            continue;
        }
        output.push_str(&text[cursor..at]);
        output.push_str(tag);
        cursor = at + secret.len();
    }
    output.push_str(&text[cursor..]);
    output
}

/// The end of the first tag of this vault that starts between `from` and `to`.
fn known_tag(entries: &Entries, text: &str, from: usize, to: usize) -> Option<usize> {
    let starts = text[from..]
        .match_indices(TAG_START)
        .map(|(at, _)| from + at);
    starts.take_while(|start| *start <= to).find_map(|start| {
        let end = start + text[start..].find(TAG_END)? + TAG_END.len();
        entries
            .by_tag
            .contains_key(&text[start..end])
            .then_some(end)
    })
}

fn walk(value: Value, change: &dyn Fn(&str) -> Result<String>) -> Result<Value> {
    Ok(match value {
        Value::String(text) => Value::String(change(&text)?),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| walk(item, change))
                .collect::<Result<_>>()?,
        ),
        Value::Object(fields) => {
            let mut changed = JsonObject::new();
            for (key, value) in fields {
                if changed
                    .insert(change(&key)?, walk(value, change)?)
                    .is_some()
                {
                    return Err(Error::invalid(
                        "Provider protection would overwrite an object key",
                    ));
                }
            }
            Value::Object(changed)
        }
        plain => plain,
    })
}
