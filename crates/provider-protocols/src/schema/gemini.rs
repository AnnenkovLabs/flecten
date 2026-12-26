//! Schemas for Gemini, which knows a small part of the OpenAPI dialect.

use fl_base::json::{flatten_root_object, stringify};
use serde_json::{Value, json};

use super::{DATA, plain_schema, set_object_type};
use crate::fields::{JsonObject, child, list, object, text};

const DROPPED: [&str; 27] = [
    "additionalProperties",
    "patternProperties",
    "unevaluatedProperties",
    "propertyNames",
    "not",
    "if",
    "then",
    "else",
    "dependentSchemas",
    "dependentRequired",
    "dependencies",
    "contains",
    "minContains",
    "maxContains",
    "uniqueItems",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "examples",
    "prefixItems",
    "readOnly",
    "writeOnly",
    "deprecated",
    "minProperties",
    "maxProperties",
    "contentMediaType",
    "contentEncoding",
];

fn is_null_schema(schema: &Value) -> bool {
    schema.get("type").is_some_and(|name| name == "null")
}

fn node(value: &Value) -> Value {
    match value {
        Value::Array(items) => items.iter().map(node).collect(),
        Value::Object(schema) => Value::Object(schema_node(schema)),
        other => other.clone(),
    }
}

fn schema_node(schema: &JsonObject) -> JsonObject {
    let mut output = JsonObject::new();
    for (key, value) in schema {
        if DROPPED.contains(&key.as_str()) {
            continue;
        }
        let value = match value.as_object() {
            _ if DATA.contains(&key.as_str()) => value.clone(),
            Some(properties) if key == "properties" => properties
                .iter()
                .map(|(name, schema)| (name.clone(), node(schema)))
                .collect(),
            _ => node(value),
        };
        output.insert(key.clone(), value);
    }
    merge_all_of(&mut output);
    one_of_to_any_of(&mut output);
    const_to_enum(&mut output);
    split_types(&mut output);
    take_null_from_any_of(&mut output);
    if output.get("type").is_some_and(|name| name == "null") {
        output.insert("type".into(), "string".into());
        output.insert("nullable".into(), true.into());
    }
    set_object_type(&mut output);
    text_enum(&mut output);
    fill_items(&mut output);
    drop_unknown_format(&mut output);
    output
}

fn merge_all_of(schema: &mut JsonObject) {
    let Some(Value::Array(branches)) = schema.get("allOf") else {
        return;
    };
    let mut merged = JsonObject::new();
    for (key, value) in branches.iter().filter_map(Value::as_object).flatten() {
        match (key.as_str(), value) {
            ("properties", Value::Object(properties)) => {
                let mut known = child(&merged, "properties").cloned().unwrap_or_default();
                known.extend(properties.clone());
                merged.insert(key.clone(), known.into());
            }
            ("required", Value::Array(names)) => {
                let mut known = list(&merged, "required").cloned().unwrap_or_default();
                for name in names.iter().filter(|name| name.is_string()) {
                    if !known.contains(name) {
                        known.push(name.clone());
                    }
                }
                merged.insert(key.clone(), known.into());
            }
            _ => {
                merged.insert(key.clone(), value.clone());
            }
        }
    }
    schema.shift_remove("allOf");
    schema.extend(merged);
}

fn one_of_to_any_of(schema: &mut JsonObject) {
    if list(schema, "oneOf").is_some()
        && let Some(branches) = schema.shift_remove("oneOf")
    {
        schema.insert("anyOf".into(), branches);
    }
}

fn const_to_enum(schema: &mut JsonObject) {
    if let Some(Value::String(value)) = schema.shift_remove("const")
        && !schema.contains_key("enum")
    {
        schema.insert("enum".into(), json!([value]));
        schema.entry("type").or_insert_with(|| "string".into());
    }
}

/// Gemini takes one type per schema and marks null beside it.
fn split_types(schema: &mut JsonObject) {
    let Some(Value::Array(types)) = schema.get("type") else {
        return;
    };
    let types: Vec<String> = types
        .iter()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect();
    let has_null = types.iter().any(|name| name == "null");
    let mut others: Vec<String> = types.into_iter().filter(|name| name != "null").collect();
    match others.len() {
        0 => {
            schema.shift_remove("type");
        }
        1 => {
            schema.insert("type".into(), others.remove(0).into());
            if has_null {
                schema.insert("nullable".into(), true.into());
            }
        }
        _ => {
            schema.shift_remove("type");
            schema.shift_remove("nullable");
            let branch = |name: String| {
                let mut branch = object(json!({ "type": name }));
                if has_null {
                    branch.insert("nullable".into(), true.into());
                }
                Value::Object(branch)
            };
            schema.insert("anyOf".into(), others.into_iter().map(branch).collect());
        }
    }
}

fn take_null_from_any_of(schema: &mut JsonObject) {
    let Some(Value::Array(branches)) = schema.get("anyOf") else {
        return;
    };
    let mut others: Vec<Value> = branches
        .iter()
        .filter(|branch| !is_null_schema(branch))
        .cloned()
        .collect();
    let has_null = others.len() < branches.len() || schema.get("nullable") == Some(&true.into());
    schema.shift_remove("nullable");
    if others.len() > 1 {
        let branches = others.iter_mut().filter_map(Value::as_object_mut);
        for branch in branches.filter(|branch| has_null && list(branch, "anyOf").is_none()) {
            branch.insert("nullable".into(), true.into());
        }
        schema.insert("anyOf".into(), others.into());
        return;
    }
    schema.shift_remove("anyOf");
    let Some(Value::Object(only)) = others.pop() else {
        return;
    };
    schema.extend(only);
    if has_null && list(schema, "anyOf").is_none() {
        schema.insert("nullable".into(), true.into());
    }
}

/// Gemini takes an enum of texts only.
fn text_enum(schema: &mut JsonObject) {
    let Some(Value::Array(values)) = schema.get("enum") else {
        return;
    };
    if schema.get("type").is_some_and(|name| name != "string") {
        schema.shift_remove("enum");
        return;
    }
    let has_null = values.iter().any(Value::is_null);
    let mut texts: Vec<Value> = Vec::new();
    for value in values.iter().filter(|value| !value.is_null()) {
        let text = value
            .as_str()
            .map_or_else(|| stringify(value), str::to_owned);
        if !texts.contains(&Value::String(text.clone())) {
            texts.push(text.into());
        }
    }
    if has_null && list(schema, "anyOf").is_none() {
        schema.insert("nullable".into(), true.into());
    }
    if texts.is_empty() {
        schema.shift_remove("enum");
        return;
    }
    schema.insert("enum".into(), texts.into());
    schema.insert("type".into(), "string".into());
}

/// Gemini refuses a list that does not say what is in it.
fn fill_items(schema: &mut JsonObject) {
    if text(schema, "type") != Some("array") || child(schema, "items").is_some() {
        return;
    }
    let first = list(schema, "items").and_then(|items| items.first());
    let items = first
        .filter(|item| item.is_object())
        .cloned()
        .unwrap_or_else(|| json!({ "type": "string" }));
    schema.insert("items".into(), items);
}

fn drop_unknown_format(schema: &mut JsonObject) {
    let is_known = matches!(
        (text(schema, "type"), text(schema, "format")),
        (Some("string"), Some("enum" | "date-time"))
            | (
                Some("number" | "integer"),
                Some("int32" | "int64" | "float" | "double"),
            )
    );
    if !is_known {
        schema.shift_remove("format");
    }
}

pub(crate) fn gemini_schema(schema: &JsonObject) -> JsonObject {
    let mut output = schema_node(&plain_schema(schema, &[]));
    if list(&output, "anyOf").is_some() {
        let root = Value::Object(output);
        let fields = root.as_object().cloned().unwrap_or_default();
        output = flatten_root_object(&fields, Some(&root));
    }
    set_object_type(&mut output);
    output
}
