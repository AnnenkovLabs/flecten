//! Redaction of structured records before they are written.

use fl_base::redact::{is_sensitive_key, redact};
use serde_json::{Map, Value};

const MAX_DEPTH: usize = 8;

/// Masks every string, and the whole value under the name of a credential or of request headers.
pub fn redact_deep(value: &Value) -> Value {
    sanitize(value, 0)
}

fn is_secret_name(key: &str) -> bool {
    is_sensitive_key(key) || key.eq_ignore_ascii_case("headers")
}

fn sanitize(value: &Value, depth: usize) -> Value {
    if depth > MAX_DEPTH {
        return Value::from("[truncated]");
    }
    match value {
        Value::String(text) => Value::from(redact(text).into_owned()),
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::Array(items) => items.iter().map(|item| sanitize(item, depth + 1)).collect(),
        Value::Object(fields) => {
            let mut result = Map::new();
            for (key, item) in fields {
                if is_secret_name(key) {
                    result.insert(key.clone(), Value::from("[redacted]"));
                } else {
                    result.insert(redact(key).into_owned(), sanitize(item, depth + 1));
                }
            }
            Value::Object(result)
        }
    }
}
