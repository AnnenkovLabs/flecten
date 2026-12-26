//! Schemas that a provider enforces: every property is required, and optional ones may be null.

use fl_base::json::flatten_root_object;
use serde_json::{Value, json};

use crate::fields::{JsonObject, child, has_type, list, object, text};

const DROPPED: [&str; 4] = ["$schema", "$id", "$comment", "format"];

fn allows_null(schema: &Value) -> bool {
    let Some(schema) = schema.as_object() else {
        return false;
    };
    let has_null_type = match schema.get("type") {
        Some(Value::Array(types)) => types.iter().any(|name| name == "null"),
        name => name.is_some_and(|name| name == "null"),
    };
    let in_branches =
        |key: &str| list(schema, key).is_some_and(|branches| branches.iter().any(allows_null));
    has_null_type || in_branches("anyOf") || in_branches("oneOf")
}

fn make_nullable(value: Value) -> Value {
    if allows_null(&value) {
        return value;
    }
    let Value::Object(mut schema) = value else {
        return value;
    };
    let is_fixed = schema.contains_key("enum") || schema.contains_key("const");
    match text(&schema, "type").filter(|_| !is_fixed) {
        Some(name) => {
            let types = json!([name, "null"]);
            schema.insert("type".into(), types);
        }
        None => match schema.get_mut("anyOf") {
            Some(Value::Array(branches)) => branches.push(json!({ "type": "null" })),
            _ => return json!({ "anyOf": [schema, { "type": "null" }] }),
        },
    }
    Value::Object(schema)
}

type Strict<T> = Result<T, &'static str>;

fn strict_list(items: &[Value]) -> Strict<Value> {
    items.iter().map(strict_node).collect()
}

fn strict_map(schemas: &JsonObject) -> Strict<JsonObject> {
    schemas
        .iter()
        .map(|(name, schema)| Ok((name.clone(), strict_node(schema)?)))
        .collect()
}

fn strict_node(value: &Value) -> Strict<Value> {
    let value = match value {
        Value::Array(items) => return strict_list(items),
        Value::Object(value) => value,
        other => return Ok(other.clone()),
    };
    if value.contains_key("patternProperties") || value.contains_key("unevaluatedProperties") {
        return Err("pattern or unevaluated properties are not supported");
    }
    if value
        .get("additionalProperties")
        .is_some_and(|open| *open != Value::Bool(false))
    {
        return Err("additionalProperties must be false");
    }
    let mut output = value.clone();
    for key in DROPPED {
        output.shift_remove(key);
    }
    if output.get("oneOf").is_some_and(Value::is_array)
        && !output.contains_key("anyOf")
        && let Some(branches) = output.shift_remove("oneOf")
    {
        output.insert("anyOf".into(), branches);
    }
    for key in ["allOf", "anyOf", "oneOf", "prefixItems"] {
        if let Some(Value::Array(branches)) = output.get_mut(key) {
            let strict = strict_list(branches)?;
            output.insert(key.to_owned(), strict);
        }
    }
    for key in ["$defs", "definitions"] {
        if let Some(definitions) = child(value, key) {
            output.insert(key.to_owned(), strict_map(definitions)?.into());
        }
    }
    if let Some(items) = value.get("items") {
        output.insert("items".into(), strict_node(items)?);
    }
    if let Some(properties) = child(value, "properties") {
        strict_object(&mut output, properties, list(value, "required"))?;
    } else if has_type(value, "object") {
        output.insert("properties".into(), json!({}));
        output.insert("required".into(), json!([]));
        output.insert("additionalProperties".into(), false.into());
    }
    Ok(Value::Object(output))
}

fn strict_object(
    output: &mut JsonObject,
    properties: &JsonObject,
    required: Option<&Vec<Value>>,
) -> Strict<()> {
    let mut names: Vec<&str> = Vec::new();
    for name in required.into_iter().flatten().filter_map(Value::as_str) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut strict = strict_map(properties)?;
    for (name, schema) in &mut strict {
        if !names.contains(&name.as_str()) {
            *schema = make_nullable(schema.take());
        }
    }
    let optional = properties.keys().map(String::as_str);
    let optional: Vec<&str> = optional.filter(|name| !names.contains(name)).collect();
    names.extend(optional);
    output.insert("type".into(), "object".into());
    output.insert("properties".into(), strict.into());
    output.insert("required".into(), json!(names));
    output.insert("additionalProperties".into(), false.into());
    Ok(())
}

/// The strict form of a schema, or why it has none.
pub(crate) fn strict_schema(schema: &JsonObject) -> Strict<JsonObject> {
    let root = Value::Object(schema.clone());
    let strict = object(strict_node(&Value::Object(flatten_root_object(
        schema,
        Some(&root),
    )))?);
    if has_type(&strict, "object") || child(&strict, "properties").is_some() {
        Ok(strict)
    } else {
        Err("the root schema must be an object")
    }
}

#[cfg(test)]
mod tests {
    use super::super::gemini_schema;
    use super::*;

    /// A tool that an endpoint takes only without the guarantee gets arguments of any shape.
    #[test]
    fn every_provider_accepts_the_schemas_of_the_tools() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../schemas/tools");
        let mut loose = Vec::new();
        for entry in std::fs::read_dir(folder).expect("the schemas").flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|kind| kind != "json") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a schema");
            let tool: Value = serde_json::from_str(&text).expect("JSON");
            let parameters = tool["parameters"].as_object().expect("parameters");
            let name = entry.file_name().to_string_lossy().into_owned();
            assert_eq!(gemini_schema(parameters)["type"], "object", "{name}");
            if strict_schema(parameters).is_err() {
                loose.push(name);
            }
        }
        loose.sort();
        // These take names that only a module, a server or a page knows.
        let expected = [
            "browser_mock.json",
            "mcp_example_use_prompt.json",
            "module.json",
        ];
        assert_eq!(loose, expected);
    }
}
