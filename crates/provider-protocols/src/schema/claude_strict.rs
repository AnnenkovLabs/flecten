//! Tool schemas within the subset of JSON Schema that Claude accepts for strict tool use.
//! <https://platform.claude.com/docs/en/build-with-claude/structured-outputs#json-schema-limitations>

use fl_base::json::stringify;
use serde_json::{Value, json};

use super::anthropic_schema;
use crate::fields::{JsonObject, child, has_type, list, object, text};

const COPIED: [&str; 5] = ["type", "title", "enum", "const", "default"];
/// Limits outside the subset. They move to the description, and the caller still checks them.
const DESCRIBED: [&str; 11] = [
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "minLength",
    "maxLength",
    "pattern",
    "minItems",
    "maxItems",
    "uniqueItems",
];
const FORMATS: [&str; 10] = [
    "date-time",
    "time",
    "date",
    "duration",
    "email",
    "hostname",
    "uri",
    "ipv4",
    "ipv6",
    "uuid",
];
/// Keywords that change the accepted shape, so leaving them out would mislead the model.
const UNSUPPORTED: [&str; 8] = [
    "$ref",
    "allOf",
    "not",
    "if",
    "prefixItems",
    "patternProperties",
    "propertyNames",
    "unevaluatedProperties",
];
const MAX_OPTIONAL: usize = 24;
const MAX_UNIONS: usize = 16;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// What the grammar of one tool uses up.
#[derive(Default)]
struct Usage {
    optional: usize,
    unions: usize,
}

/// A list that may be empty or needs one item is all the subset has.
fn is_small_min_items(value: &Value) -> bool {
    matches!(value.as_f64(), Some(0.0 | 1.0))
}

fn describe(schema: &JsonObject) -> Option<String> {
    let limits: Vec<String> = DESCRIBED
        .iter()
        .filter_map(|key| Some((*key, schema.get(*key)?)))
        .filter(|(key, value)| *key != "minItems" || !is_small_min_items(value))
        // The implicit range of safe integers says nothing about the field.
        .filter(|(_, value)| value.as_f64().is_none_or(|n| n.abs() != MAX_SAFE_INTEGER))
        .map(|(key, value)| match value.as_str() {
            Some(text) => format!("{key} {text}"),
            None => format!("{key} {}", stringify(value)),
        })
        .collect();
    let own = text(schema, "description").unwrap_or_default().to_owned();
    let note = match limits.is_empty() {
        true => String::new(),
        false => format!("Constraints: {}.", limits.join(", ")),
    };
    let parts: Vec<String> = [own, note]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn strict_object(schema: &JsonObject, usage: &mut Usage) -> Option<JsonObject> {
    if schema
        .get("additionalProperties")
        .is_some_and(|open| *open != Value::Bool(false))
    {
        return None;
    }
    let required = list(schema, "required").cloned().unwrap_or_default();
    let mut properties = JsonObject::new();
    for (name, value) in child(schema, "properties").into_iter().flatten() {
        properties.insert(name.clone(), strict_node(value, usage)?.into());
        if !required.iter().any(|known| known == name) {
            usage.optional += 1;
        }
    }
    Some(object(json!({
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })))
}

fn strict_node(schema: &Value, usage: &mut Usage) -> Option<JsonObject> {
    let schema = schema.as_object()?;
    if UNSUPPORTED.iter().any(|key| schema.contains_key(*key)) {
        return None;
    }
    let description = describe(schema);
    if let Some(branches) = schema.get("anyOf").or_else(|| schema.get("oneOf")) {
        if schema.contains_key("type") || schema.contains_key("properties") {
            return None;
        }
        usage.unions += 1;
        let branches = branches.as_array()?.iter();
        let branches: Option<Vec<JsonObject>> =
            branches.map(|branch| strict_node(branch, usage)).collect();
        let mut output = object(json!({ "anyOf": branches? }));
        if let Some(description) = description {
            output.insert("description".into(), description.into());
        }
        return Some(output);
    }
    if !["type", "enum", "const"]
        .iter()
        .any(|key| schema.contains_key(*key))
    {
        return None;
    }
    let mut output: JsonObject = COPIED
        .iter()
        .filter_map(|key| Some(((*key).to_owned(), schema.get(*key)?.clone())))
        .collect();
    if let Some(description) = description {
        output.insert("description".into(), description.into());
    }
    if let Some(format) = text(schema, "format").filter(|format| FORMATS.contains(format)) {
        output.insert("format".into(), format.into());
    }
    if let Some(least) = schema
        .get("minItems")
        .filter(|value| is_small_min_items(value))
    {
        output.insert("minItems".into(), least.clone());
    }
    let is = |name: &str| match schema.get("type") {
        Some(Value::Array(types)) => types.iter().any(|known| known == name),
        known => known.is_some_and(|known| known == name),
    };
    if list(schema, "type").is_some() {
        usage.unions += 1;
    }
    if is("array") {
        output.insert(
            "items".into(),
            strict_node(schema.get("items")?, usage)?.into(),
        );
    }
    if is("object") {
        output.extend(strict_object(schema, usage)?);
    }
    Some(output)
}

/// The strict form of a tool schema, or nothing when Claude cannot enforce its shape.
pub(crate) fn claude_strict_schema(parameters: &JsonObject) -> Option<JsonObject> {
    let mut usage = Usage::default();
    let schema = Value::Object(anthropic_schema(parameters));
    strict_node(&schema, &mut usage)
        .filter(|output| has_type(output, "object"))
        .filter(|_| usage.optional <= MAX_OPTIONAL && usage.unions <= MAX_UNIONS)
}
