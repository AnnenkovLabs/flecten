//! Changes one rejected value into the type its schema asks for.

use fl_base::json::parse_tool_args;
use fl_base::strings::trim;
use fl_ports::ArgumentStep;
use serde_json::{Number, Value};

use super::aliases::is_path_key;
use super::schema::{navigate, note, remove, schema_at, schema_type, unwrap_markdown_link};

/// A number as a loose caller writes it in a string.
fn number(text: &str) -> Option<f64> {
    let text = trim(text);
    let radix = match text.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => return text.parse().ok().filter(|value: &f64| value.is_finite()),
    };
    u64::from_str_radix(&text[2..], radix)
        .ok()
        .map(|value| value as f64)
}

fn json_number(value: f64) -> Option<Value> {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        Some(Value::from(value as i64))
    } else {
        Number::from_f64(value).map(Value::Number)
    }
}

/// Parses `text` when it starts like the container the schema wants.
fn embedded(text: &str, open: char) -> Option<Value> {
    trim(text)
        .starts_with(open)
        .then(|| parse_tool_args(Value::String(text.to_owned()), false))
}

pub(super) fn repair_path(
    root: &mut Value,
    path: &[ArgumentStep],
    schema: &Value,
    notes: &mut Vec<String>,
) {
    let Some((key, parent_path)) = path.split_last() else {
        return;
    };
    let Some(field) = path.iter().rev().find_map(|step| match step {
        ArgumentStep::Key(key) => Some(key.as_str()),
        ArgumentStep::Index(_) => None,
    }) else {
        return;
    };
    let Some(node) = schema_at(schema, path) else {
        return;
    };
    let required = match key {
        ArgumentStep::Key(key) => schema_at(schema, parent_path)
            .and_then(|parent| parent.get("required")?.as_array())
            .is_some_and(|list| list.iter().any(|name| name == key)),
        ArgumentStep::Index(_) => true,
    };
    let kind = schema_type(node);
    let value = navigate(root, path).map(|value| &*value);

    if !required && value.is_none_or(Value::is_null) {
        let what = if value.is_some() { "null" } else { "undefined" };
        if navigate(root, parent_path).is_some_and(|parent| remove(parent, key)) {
            note(
                notes,
                format!("Dropped {what} `{field}`; omit optional fields instead."),
            );
        }
        return;
    }
    let Some(value) = value else {
        return;
    };

    let (replacement, said) = match (kind, value) {
        (Some("array"), Value::Object(map)) if map.is_empty() => {
            if navigate(root, parent_path).is_some_and(|parent| remove(parent, key)) {
                note(
                    notes,
                    format!(
                        "Dropped empty object placeholder from `{field}`; send an array instead."
                    ),
                );
            }
            return;
        }
        (Some("array"), Value::Array(_) | Value::Null) => return,
        (Some("array"), other) => match other.as_str().and_then(|text| embedded(text, '[')) {
            Some(parsed @ Value::Array(_)) => {
                (parsed, format!("Parsed JSON-stringified array `{field}`."))
            }
            _ => (
                Value::Array(vec![other.clone()]),
                format!("Wrapped bare `{field}` in a one-element array."),
            ),
        },
        (Some("object"), Value::String(text)) => match embedded(text, '{') {
            Some(parsed @ Value::Object(_)) => {
                (parsed, format!("Parsed JSON-stringified object `{field}`."))
            }
            _ => return,
        },
        (Some(kind @ ("number" | "integer")), Value::String(text)) => {
            let parsed = number(text)
                .filter(|value| kind != "integer" || value.fract() == 0.0)
                .and_then(json_number);
            let Some(parsed) = parsed else {
                return;
            };
            (parsed, format!("Coerced string `{field}` to a {kind}."))
        }
        (Some("boolean"), Value::String(text)) if text == "true" || text == "false" => (
            Value::Bool(text == "true"),
            format!("Coerced string `{field}` to a boolean."),
        ),
        (Some("string"), Value::String(text)) if is_path_key(field) => {
            let Some(target) = unwrap_markdown_link(text) else {
                return;
            };
            (
                Value::String(target),
                format!("Stripped markdown link from `{field}`."),
            )
        }
        _ => return,
    };
    if let Some(slot) = navigate(root, path) {
        *slot = replacement;
        note(notes, said);
    }
}
