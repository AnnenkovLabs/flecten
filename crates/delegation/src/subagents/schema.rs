//! Checks JSON against a schema and says what is wrong in words a model can act on.

use fl_base::{Error, Result};
use fl_proto::Issue;
use jsonschema::ValidationError;
use jsonschema::error::ValidationErrorKind as Kind;
use serde_json::Value;

/// What keeps `value` from fitting `schema`; empty when it fits.
pub(super) fn issues(schema: &Value, value: &Value) -> Result<Vec<Issue>> {
    let validator = jsonschema::validator_for(schema)
        .map_err(|error| Error::internal(format!("The result schema is invalid: {error}")))?;
    let mut found = Vec::new();
    for error in validator.iter_errors(value) {
        collect(schema, &error, &mut found);
    }
    // A value outside a list of options has often the wrong type too, which says the same.
    found.dedup();
    Ok(found)
}

fn collect(schema: &Value, error: &ValidationError<'_>, found: &mut Vec<Issue>) {
    // The part of the schema that holds the keyword which failed.
    let keyword = error.schema_path().as_str();
    let holder = keyword
        .rsplit_once('/')
        .and_then(|(holder, _)| schema.pointer(holder));
    let holder = holder.unwrap_or(&Value::Null);
    let mut path: Vec<String> = pointer_parts(error.instance_path().as_str());
    let message = match error.kind() {
        Kind::AnyOf { context } => {
            // The option of the right type explains the mistake.
            let same_type = |errors: &&Vec<ValidationError<'static>>| {
                !errors.iter().any(|inner| {
                    matches!(inner.kind(), Kind::Type { .. })
                        && inner.instance_path() == error.instance_path()
                })
            };
            if let Some(errors) = context.iter().find(same_type) {
                errors
                    .iter()
                    .for_each(|inner| collect(schema, inner, found));
                return;
            }
            error.to_string()
        }
        Kind::Required { property } => {
            let name = property.as_str().unwrap_or_default();
            path.push(name.to_owned());
            expected(&holder["properties"][name], None)
        }
        Kind::Type { .. } | Kind::Enum { .. } => expected(holder, Some(error.instance())),
        Kind::Constant { expected_value } => format!("Invalid input: expected {expected_value}"),
        Kind::AdditionalProperties { unexpected } => {
            let names: Vec<String> = unexpected
                .iter()
                .map(|name| format!("\"{name}\""))
                .collect();
            let word = if names.len() == 1 { "key" } else { "keys" };
            format!("Unrecognized {word}: {}", names.join(", "))
        }
        Kind::MinLength { limit } => {
            format!("Too small: expected string to have >={limit} characters")
        }
        Kind::MaxLength { limit } => {
            format!("Too big: expected string to have <={limit} characters")
        }
        Kind::MinItems { limit } => format!("Too small: expected array to have >={limit} items"),
        Kind::Minimum { limit } => format!("Too small: expected number to be >={limit}"),
        Kind::ExclusiveMinimum { limit } => format!("Too small: expected number to be >{limit}"),
        Kind::Maximum { limit } => format!("Too big: expected number to be <={limit}"),
        _ => error.to_string(),
    };
    found.push(Issue {
        path: path.join("."),
        message,
    });
}

/// What a field has to be; `None` stands for an absent one.
fn expected(schema: &Value, got: Option<&Value>) -> String {
    if let Some(options) = schema["enum"].as_array() {
        let options: Vec<String> = options.iter().map(Value::to_string).collect();
        return format!("Invalid option: expected one of {}", options.join("|"));
    }
    let types = &schema["type"];
    let name = types
        .as_str()
        .or_else(|| types[0].as_str())
        .unwrap_or("value");
    let name = match (name, got) {
        ("integer", Some(Value::Number(_))) => "int",
        ("integer", _) => "number",
        _ => name,
    };
    let got = match got {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    };
    format!("Invalid input: expected {name}, received {got}")
}

fn pointer_parts(pointer: &str) -> Vec<String> {
    let parts = pointer.split('/').skip(1);
    parts
        .map(|part| part.replace("~1", "/").replace("~0", "~"))
        .collect()
}

/// Puts in the defaults of absent fields and drops unknown ones when asked to.
pub(super) fn complete(schema: &Value, value: &mut Value, drop_unknown: bool) {
    for option in schema["anyOf"].as_array().into_iter().flatten() {
        complete(option, value, drop_unknown);
    }
    match value {
        Value::Object(fields) => {
            let Some(known) = schema["properties"].as_object() else {
                return;
            };
            if drop_unknown && schema["additionalProperties"] == Value::Bool(false) {
                fields.retain(|name, _| known.contains_key(name));
            }
            for (name, schema) in known {
                if let Some(field) = fields.get_mut(name) {
                    complete(schema, field, drop_unknown);
                } else if let Some(default) = schema.get("default") {
                    fields.insert(name.clone(), default.clone());
                }
            }
        }
        Value::Array(items) => {
            items
                .iter_mut()
                .for_each(|item| complete(&schema["items"], item, drop_unknown));
        }
        _ => {}
    }
}
