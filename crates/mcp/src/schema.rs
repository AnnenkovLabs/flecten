//! Values checked against the JSON schemas of servers.

use fl_base::json::{js_number, stringify};
use fl_base::{Error, Result};
use jsonschema::error::{TypeKind, ValidationErrorKind as Kind};
use jsonschema::{ValidationError, Validator};
use serde_json::Value;

/// A schema ready for use.
pub(crate) fn compile(schema: &Value) -> Result<Validator> {
    jsonschema::options()
        .should_validate_formats(true)
        .build(schema)
        .map_err(|error| Error::invalid(error.to_string()))
}

/// Everything that keeps `value` from fitting, on one line. Nothing when it fits.
pub(crate) fn mismatch(validator: &Validator, value: &Value) -> Option<String> {
    let mut found = Vec::new();
    for error in validator.iter_errors(value) {
        explain(&error, &mut found);
    }
    (!found.is_empty()).then(|| found.join(", "))
}

fn explain(error: &ValidationError<'_>, found: &mut Vec<String>) {
    let mut times = 1;
    let message = match error.kind() {
        Kind::Required { property } => {
            format!(
                "must have required property '{}'",
                property.as_str().unwrap_or_default()
            )
        }
        Kind::Type { kind } => {
            let types = match kind {
                TypeKind::Single(kind) => kind.to_string(),
                TypeKind::Multiple(kinds) => {
                    let names: Vec<String> = kinds.iter().map(|kind| kind.to_string()).collect();
                    names.join(",")
                }
            };
            format!("must be {types}")
        }
        Kind::AdditionalProperties { unexpected } => {
            times = unexpected.len();
            "must NOT have additional properties".to_owned()
        }
        Kind::Enum { .. } => "must be equal to one of the allowed values".to_owned(),
        Kind::Constant { .. } => "must be equal to constant".to_owned(),
        Kind::MinLength { limit } => format!("must NOT have fewer than {limit} characters"),
        Kind::MaxLength { limit } => format!("must NOT have more than {limit} characters"),
        Kind::MinItems { limit } => format!("must NOT have fewer than {limit} items"),
        Kind::MaxItems { limit } => format!("must NOT have more than {limit} items"),
        Kind::MinProperties { limit } => format!("must NOT have fewer than {limit} properties"),
        Kind::MaxProperties { limit } => format!("must NOT have more than {limit} properties"),
        Kind::Minimum { limit } => format!("must be >= {}", stringify(limit)),
        Kind::Maximum { limit } => format!("must be <= {}", stringify(limit)),
        Kind::ExclusiveMinimum { limit } => format!("must be > {}", stringify(limit)),
        Kind::ExclusiveMaximum { limit } => format!("must be < {}", stringify(limit)),
        Kind::MultipleOf { multiple_of } => {
            format!("must be multiple of {}", js_number(*multiple_of))
        }
        Kind::Pattern { pattern } => format!("must match pattern \"{pattern}\""),
        Kind::Format { format } => format!("must match format \"{format}\""),
        Kind::AnyOf { context } => {
            context
                .iter()
                .flatten()
                .for_each(|inner| explain(inner, found));
            "must match a schema in anyOf".to_owned()
        }
        Kind::OneOfNotValid { context } => {
            context
                .iter()
                .flatten()
                .for_each(|inner| explain(inner, found));
            "must match exactly one schema in oneOf".to_owned()
        }
        Kind::OneOfMultipleValid { .. } => "must match exactly one schema in oneOf".to_owned(),
        Kind::Not { .. } => "must NOT be valid".to_owned(),
        _ => error.to_string(),
    };
    let line = format!("data{} {message}", error.instance_path().as_str());
    found.extend(std::iter::repeat_n(line, times));
}

/// Whether two JSON values are the same, with `1` and `1.0` as one number.
pub(crate) fn same_json(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => {
            left == right || left.as_f64() == right.as_f64()
        }
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| same_json(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .all(|(key, value)| right.get(key).is_some_and(|other| same_json(value, other)))
        }
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn check(schema: Value, value: Value) -> Option<String> {
        mismatch(&compile(&schema).unwrap(), &value)
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        let schema = json!({
            "type": "object",
            "properties": {"q": {"type": "string", "minLength": 2}, "n": {"type": ["integer", "null"], "minimum": 1}},
            "required": ["q"],
            "additionalProperties": false
        });
        assert_eq!(check(schema.clone(), json!({"q": "ab", "n": null})), None);
        assert_eq!(
            check(schema.clone(), json!({})).as_deref(),
            Some("data must have required property 'q'")
        );
        let text = check(schema, json!({"q": 1, "n": 0, "x": 1, "y": 2})).unwrap();
        for part in ["data/q must be string", "data/n must be >= 1"] {
            assert!(text.contains(part), "{text}");
        }
        assert_eq!(
            text.matches("data must NOT have additional properties")
                .count(),
            2
        );
    }

    #[test]
    fn a_schema_that_cannot_be_used_is_an_error() {
        assert!(compile(&json!({"type": "object", "$ref": "#/nowhere"})).is_err());
    }

    #[test]
    fn numbers_are_equal_by_value() {
        assert!(same_json(
            &json!({"a": [1, {"b": 2.0}]}),
            &json!({"a": [1.0, {"b": 2}]})
        ));
        assert!(!same_json(&json!({"a": 1}), &json!({"a": 1, "b": 1})));
    }
}
