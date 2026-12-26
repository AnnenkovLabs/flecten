//! Reading and writing the fields of JSON objects.

pub(crate) use fl_base::json::JsonObject;
use serde_json::Value;

/// The object that a `json!` literal writes.
pub(crate) fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

/// The text of a field.
pub(crate) fn text<'a>(fields: &'a JsonObject, key: &str) -> Option<&'a str> {
    fields.get(key)?.as_str()
}

/// The text of a field that has some.
pub(crate) fn filled<'a>(fields: &'a JsonObject, key: &str) -> Option<&'a str> {
    text(fields, key).filter(|text| !text.is_empty())
}

pub(crate) fn child<'a>(fields: &'a JsonObject, key: &str) -> Option<&'a JsonObject> {
    fields.get(key)?.as_object()
}

pub(crate) fn list<'a>(fields: &'a JsonObject, key: &str) -> Option<&'a Vec<Value>> {
    fields.get(key)?.as_array()
}

/// A whole number that is not negative, also one that is written as `1.0`.
pub(crate) fn whole(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let number = value.as_f64()?;
        (number >= 0.0 && number.fract() == 0.0).then_some(number as u64)
    })
}

/// A whole number in a field.
pub(crate) fn count(fields: &JsonObject, key: &str) -> Option<u64> {
    whole(fields.get(key)?)
}

pub(crate) fn has_type(fields: &JsonObject, name: &str) -> bool {
    text(fields, "type") == Some(name)
}
