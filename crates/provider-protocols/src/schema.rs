//! Tool and answer schemas in the subset of JSON Schema that each provider accepts.

mod claude_strict;
mod gemini;
mod strict;

use std::sync::Arc;

use fl_base::json::{flatten_root_object, json_pointer};
use fl_events::provider::StructuredOutputFormat;
use serde_json::{Value, json};

use crate::fields::{JsonObject, child, text};

pub(crate) use claude_strict::claude_strict_schema;
pub(crate) use gemini::gemini_schema;
pub(crate) use strict::strict_schema;

/// Told that a schema is sent without the guarantee the settings asked for.
pub type Warn = Arc<dyn Fn(&str) + Send + Sync>;

/// Writes the warning to the error output of the process.
pub fn default_warn() -> Warn {
    Arc::new(|message| eprintln!("[FLECTEN_PROVIDER_SCHEMA] Warning: {message}"))
}

/// Keywords whose value holds schemas by names that a person chose.
const SCHEMA_MAPS: [&str; 3] = ["properties", "patternProperties", "dependentSchemas"];
/// Keywords whose value is data and not a schema.
const DATA: [&str; 4] = ["const", "default", "enum", "examples"];
const LOCAL: [&str; 6] = ["$ref", "$defs", "definitions", "$schema", "$id", "$comment"];

/// The schema with its references written out. What is left of a reference that goes in circles is
/// a schema that allows anything.
struct Resolver<'a> {
    root: &'a Value,
    /// Keywords that the provider does not know.
    dropped: &'a [&'a str],
    /// The references that are being written out.
    open: Vec<&'a str>,
}

impl<'a> Resolver<'a> {
    fn value(&mut self, value: &'a Value) -> Value {
        match value {
            Value::Array(items) => items.iter().map(|item| self.value(item)).collect(),
            Value::Object(schema) => Value::Object(self.schema(schema)),
            other => other.clone(),
        }
    }

    fn schema(&mut self, schema: &'a JsonObject) -> JsonObject {
        let mut output = self.referenced(schema).unwrap_or_default();
        for (key, value) in schema {
            let key = key.as_str();
            if LOCAL.contains(&key) || self.dropped.contains(&key) {
                continue;
            }
            let value = match value.as_object() {
                _ if DATA.contains(&key) => value.clone(),
                Some(map) if SCHEMA_MAPS.contains(&key) => Value::Object(
                    map.iter()
                        .map(|(name, schema)| (name.clone(), self.value(schema)))
                        .collect(),
                ),
                _ => self.value(value),
            };
            output.insert(key.to_owned(), value);
        }
        output
    }

    fn referenced(&mut self, schema: &'a JsonObject) -> Option<JsonObject> {
        let reference = text(schema, "$ref").filter(|name| !self.open.contains(name))?;
        let target = json_pointer(reference, self.root)?.as_object()?;
        self.open.push(reference);
        let resolved = self.schema(target);
        self.open.pop();
        Some(resolved)
    }
}

/// A schema without references, with one object at its root, and without the `dropped` keywords.
fn plain_schema(schema: &JsonObject, dropped: &[&str]) -> JsonObject {
    let root = Value::Object(schema.clone());
    let mut resolver = Resolver {
        root: &root,
        dropped,
        open: Vec::new(),
    };
    let resolved = resolver.value(&root);
    let fields = resolved.as_object().cloned().unwrap_or_default();
    flatten_root_object(&fields, Some(&resolved))
}

fn set_object_type(schema: &mut JsonObject) {
    if !schema.contains_key("type") && child(schema, "properties").is_some() {
        schema.insert("type".into(), "object".into());
    }
}

fn object_schema(schema: &JsonObject, dropped: &[&str]) -> JsonObject {
    let mut output = plain_schema(schema, dropped);
    set_object_type(&mut output);
    output
}

pub(crate) fn anthropic_schema(schema: &JsonObject) -> JsonObject {
    object_schema(schema, &[])
}

pub(crate) fn openai_schema(schema: &JsonObject) -> JsonObject {
    object_schema(schema, &["format"])
}

/// A tool for an OpenAI endpoint: its parameters, and whether they are strict.
pub(crate) fn openai_parameters(
    name: &str,
    schema: &JsonObject,
    wants_strict: bool,
    warn: &Warn,
) -> (JsonObject, bool) {
    let parameters = openai_schema(schema);
    if !wants_strict {
        return (parameters, false);
    }
    match strict_schema(&parameters) {
        Ok(strict) => (strict, true),
        Err(reason) => {
            warn(&format!("strict tools disabled for \"{name}\": {reason}"));
            (parameters, false)
        }
    }
}

/// The name, the schema and the strictness of an answer format of OpenAI.
pub(crate) fn json_schema_format(format: StructuredOutputFormat, warn: &Warn) -> JsonObject {
    let StructuredOutputFormat {
        name,
        schema,
        strict,
    } = format;
    let strict_form = strict.then(|| strict_schema(&schema));
    if let Some(Err(reason)) = &strict_form {
        warn(&format!(
            "structured output for \"{name}\" is not strict-compatible: {reason}"
        ));
    }
    let (schema, strict) = match strict_form {
        Some(Ok(strict)) => (strict, true),
        _ => (schema, false),
    };
    crate::fields::object(json!({ "name": name, "schema": schema, "strict": strict }))
}
