//! What a client sends to the app, with readers for its fields.

use std::collections::BTreeMap;

use fl_base::json::JsonObject;
use fl_base::{Error, Result, strings as text_tools, utf16};
use serde_json::Value;

/// Longest text of a command, in UTF-16 units.
const MAX_TEXT: usize = 200_000;
/// Longest session, queue or client id.
const MAX_ID: usize = 200;

/// A command: an object with its name in `type`.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandInput {
    kind: String,
    fields: JsonObject,
}

/// Part of a list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Page {
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

impl CommandInput {
    /// Reads a message of a client.
    pub fn parse(value: Value) -> Result<Self> {
        let Value::Object(fields) = value else {
            return Err(Error::invalid("command needs a valid type"));
        };
        let Some(kind) = fields.get("type").and_then(Value::as_str) else {
            return Err(Error::invalid("command needs a valid type"));
        };
        Ok(Self {
            kind: kind.into(),
            fields,
        })
    }

    /// A command made in the app; a `type` in `fields` is replaced.
    pub fn new(kind: &str, mut fields: JsonObject) -> Self {
        fields.insert("type".into(), kind.into());
        Self {
            kind: kind.into(),
            fields,
        }
    }

    /// Name of the command, such as `sessions.list`.
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// Id that the response repeats.
    pub fn request_id(&self) -> Option<&str> {
        self.fields.get("requestId").and_then(Value::as_str)
    }

    /// A field as it came; `None` when it is absent.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.fields.get(key)
    }

    /// The whole object with `type`, for a schema.
    pub fn to_value(&self) -> Value {
        Value::Object(self.fields.clone())
    }

    /// `to_value` without a copy.
    pub fn into_value(self) -> Value {
        Value::Object(self.fields)
    }

    /// The object without the ids of this connection, to send it to another runtime.
    pub fn forwarded(&self) -> JsonObject {
        let mut fields = self.fields.clone();
        fields.remove("requestId");
        fields.remove("clientId");
        fields
    }

    /// A text that has to say something; it comes back untrimmed.
    pub fn required(&self, key: &str) -> Result<&str> {
        self.required_or(key, &format!("{key} is required"))
    }

    /// `required` with a message of its own.
    pub fn required_or(&self, key: &str, message: &str) -> Result<&str> {
        self.fields
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !text_tools::trim(value).is_empty())
            .ok_or_else(|| Error::invalid(message))
    }

    /// `required` for text that the user wrote, which has a longest size.
    pub fn text(&self, key: &str) -> Result<&str> {
        let value = self.required(key)?;
        if utf16::len(value) > MAX_TEXT {
            return Err(Error::invalid(format!("{key} is too long")));
        }
        Ok(value)
    }

    /// A switch; absent is false.
    pub fn flag(&self, key: &str) -> Result<bool> {
        match self.fields.get(key) {
            None => Ok(false),
            Some(Value::Bool(value)) => Ok(*value),
            Some(_) => Err(Error::invalid(format!("{key} must be true or false"))),
        }
    }

    /// A whole number from zero; absent is `None`.
    pub fn count(&self, key: &str) -> Result<Option<u64>> {
        let Some(value) = self.fields.get(key) else {
            return Ok(None);
        };
        // `5.0` is a whole number too.
        let number = value.as_u64().or_else(|| {
            value
                .as_f64()
                .filter(|number| number.fract() == 0.0 && *number >= 0.0)
                .map(|number| number as u64)
        });
        number
            .map(Some)
            .ok_or_else(|| Error::invalid(format!("{key} must be a non-negative integer")))
    }

    /// `limit` and `offset`.
    pub fn page(&self) -> Result<Page> {
        Ok(Page {
            limit: self.count("limit")?,
            offset: self.count("offset")?,
        })
    }

    /// The texts of a list; other values are left out, and anything but a list is empty.
    pub fn strings(&self, key: &str) -> Vec<String> {
        let Some(Value::Array(items)) = self.fields.get(key) else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    }

    /// The texts of an object, such as HTTP headers; `None` for anything but an object.
    pub fn headers(&self, key: &str) -> Option<BTreeMap<String, String>> {
        let fields = self.fields.get(key)?.as_object()?;
        Some(
            fields
                .iter()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect(),
        )
    }

    /// A session, queue or client id; absent is `None`.
    pub fn optional_id(&self, key: &str) -> Result<Option<&str>> {
        match self.fields.get(key) {
            None => Ok(None),
            Some(Value::String(value)) if is_session_id(value) => Ok(Some(value)),
            Some(_) => Err(Error::invalid(format!("{key} is invalid"))),
        }
    }
}

/// Whether a text can be a session, queue or client id. They are file names: letters, digits,
/// underscore and dash.
pub fn is_session_id(value: &str) -> bool {
    (1..=MAX_ID).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}
