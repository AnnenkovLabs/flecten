//! Arguments against a JSON schema, as the issues the repair and the model work on.

use fl_base::json::{JsonObject, js_number, stringify};
use fl_ports::{ArgumentIssue, ArgumentStep};
use fl_proto::Issue;
use jsonschema::ValidationError;
use jsonschema::error::{TypeKind, ValidationErrorKind as Kind};
use serde_json::Value;

/// Everything that keeps `value` from fitting `schema`. Empty when it fits.
pub(crate) fn check(schema: &JsonObject, value: &Value) -> Vec<ArgumentIssue> {
    let schema = Value::Object(schema.clone());
    let validator = match jsonschema::validator_for(&schema) {
        Ok(validator) => validator,
        Err(error) => return vec![issue(Vec::new(), format!("Unusable tool schema: {error}"))],
    };
    validator
        .iter_errors(value)
        .map(|error| explain(&error, value))
        .collect()
}

pub(crate) fn issue(path: Vec<ArgumentStep>, message: impl Into<String>) -> ArgumentIssue {
    ArgumentIssue {
        path,
        message: message.into(),
        unknown_keys: Vec::new(),
    }
}

pub(crate) fn at(key: &str, message: impl Into<String>) -> ArgumentIssue {
    issue(vec![ArgumentStep::Key(key.into())], message)
}

/// What keeps `args` from being one of the commands named by `tag`, where `found` refused them. The
/// advertised schema names every field of a wrong type and every unknown one, which repair needs;
/// the rest only the command knows.
pub(crate) fn refused(
    schema: &JsonObject,
    tag: &str,
    args: &Value,
    found: Issue,
) -> Vec<ArgumentIssue> {
    // Without a command nobody can tell which fields belong, so repair must not drop any.
    if args.get(tag).is_none() {
        return vec![at(tag, "Required field is missing")];
    }
    let mut issues = check(schema, args);
    let is_tag = |issue: &ArgumentIssue| issue.path == [ArgumentStep::Key(tag.into())];
    if issues.iter().any(is_tag) {
        issues.retain(is_tag);
    }
    if !issues.is_empty() {
        return issues;
    }
    let pointer = if found.path.is_empty() {
        String::new()
    } else {
        format!("/{}", found.path.replace('.', "/"))
    };
    vec![issue(steps(&pointer, args), found.message)]
}

/// The steps of a JSON pointer; a number is an index only where the value is an array.
fn steps(pointer: &str, value: &Value) -> Vec<ArgumentStep> {
    let mut node = Some(value);
    pointer
        .split('/')
        .skip(1)
        .map(|part| {
            let key = part.replace("~1", "/").replace("~0", "~");
            let index = key
                .parse()
                .ok()
                .filter(|_| node.is_some_and(Value::is_array));
            node = match index {
                Some(index) => node.and_then(|node| node.get::<usize>(index)),
                None => node.and_then(|node| node.get(key.as_str())),
            };
            index.map_or(ArgumentStep::Key(key), ArgumentStep::Index)
        })
        .collect()
}

fn kind_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn explain(error: &ValidationError<'_>, root: &Value) -> ArgumentIssue {
    let mut path = steps(error.instance_path().as_str(), root);
    let number = |limit: &Value| limit.as_f64().map_or_else(|| stringify(limit), js_number);
    let mut unknown_keys = Vec::new();
    let message = match error.kind() {
        Kind::Required { property } => {
            path.push(ArgumentStep::Key(
                property.as_str().unwrap_or_default().into(),
            ));
            "Required field is missing".to_owned()
        }
        Kind::Type { kind } => {
            let expected = match kind {
                TypeKind::Single(kind) => kind.to_string(),
                TypeKind::Multiple(kinds) => {
                    let names: Vec<String> = kinds.iter().map(|kind| kind.to_string()).collect();
                    names.join(" or ")
                }
            };
            format!(
                "Invalid input: expected {expected}, received {}",
                kind_name(error.instance())
            )
        }
        Kind::AdditionalProperties { unexpected } => {
            unknown_keys = unexpected.clone();
            let keys: Vec<String> = unexpected.iter().map(|key| format!("\"{key}\"")).collect();
            format!("Unrecognized key(s): {}", keys.join(", "))
        }
        Kind::Enum { options } => {
            let options: Vec<String> = options
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .map(stringify)
                .collect();
            format!("Invalid option: expected one of {}", options.join("|"))
        }
        Kind::Constant { expected_value } => {
            format!("Invalid input: expected {}", stringify(expected_value))
        }
        Kind::MinLength { limit } => format!("Too short: expected at least {limit} characters"),
        Kind::MaxLength { limit } => format!("Too long: expected at most {limit} characters"),
        Kind::MinItems { limit } => format!("Too small: expected at least {limit} items"),
        Kind::MaxItems { limit } => format!("Too big: expected at most {limit} items"),
        Kind::Minimum { limit } => format!("Too small: expected at least {}", number(limit)),
        Kind::Maximum { limit } => format!("Too big: expected at most {}", number(limit)),
        Kind::ExclusiveMinimum { limit } => {
            format!("Too small: expected more than {}", number(limit))
        }
        Kind::ExclusiveMaximum { limit } => {
            format!("Too big: expected less than {}", number(limit))
        }
        _ => "Invalid input".to_owned(),
    };
    ArgumentIssue {
        path,
        message,
        unknown_keys,
    }
}

/// Puts the `default` of every absent property in, and the fields in the order of the schema: equal
/// calls read the same whatever order they were sent in.
pub(crate) fn fill_defaults(schema: &Value, value: &mut Value) {
    match value {
        Value::Object(fields) => {
            let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
                return;
            };
            let mut sent = std::mem::take(fields);
            for (name, property) in properties {
                let mut field = sent.shift_remove(name);
                if let Some(field) = &mut field {
                    fill_defaults(property, field);
                }
                if let Some(field) = field.or_else(|| property.get("default").cloned()) {
                    fields.insert(name.clone(), field);
                }
            }
            fields.append(&mut sent);
        }
        Value::Array(items) => {
            if let Some(item) = schema.get("items") {
                items
                    .iter_mut()
                    .for_each(|value| fill_defaults(item, value));
            }
        }
        _ => {}
    }
}

/// Trims the string under `key` of an object, when it is one.
pub(crate) fn trim_key(value: &mut Value, key: &str) {
    if let Some(Value::String(text)) = value.get_mut(key) {
        let trimmed = fl_base::strings::trim(text);
        if trimmed.len() != text.len() {
            *text = trimmed.to_owned();
        }
    }
}

/// Drops the keys that `schema` does not name, for the tools that ignore them.
pub(crate) fn strip_unknown(schema: &Value, value: &mut Value) {
    let properties = schema.get("properties").and_then(Value::as_object);
    match value {
        Value::Object(fields) => {
            if let Some(properties) = properties {
                fields.retain(|name, _| properties.contains_key(name));
                for (name, field) in fields.iter_mut() {
                    strip_unknown(&properties[name], field);
                }
            }
        }
        Value::Array(items) => {
            if let Some(item) = schema.get("items") {
                items
                    .iter_mut()
                    .for_each(|value| strip_unknown(item, value));
            }
        }
        _ => {}
    }
}
