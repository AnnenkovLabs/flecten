//! Walking arguments beside their JSON schema.

use fl_base::json::JsonObject;
use fl_ports::ArgumentStep;
use serde_json::Value;

use super::aliases::{field_aliases_for, is_path_key};

pub(super) fn schema_type(node: &Value) -> Option<&str> {
    match node.get("type") {
        Some(Value::String(kind)) => Some(kind),
        Some(Value::Array(kinds)) => {
            let mut named = kinds.iter().filter(|kind| *kind != "null");
            named.next().filter(|_| named.next().is_none())?.as_str()
        }
        _ if node.get("properties").is_some() => Some("object"),
        _ if node.get("items").is_some() => Some("array"),
        _ => None,
    }
}

fn properties(schema: &Value) -> Option<&JsonObject> {
    schema.get("properties")?.as_object()
}

pub(super) fn schema_at<'a>(root: &'a Value, path: &[ArgumentStep]) -> Option<&'a Value> {
    path.iter().try_fold(root, |node, step| match step {
        ArgumentStep::Index(_) => node.get("items"),
        ArgumentStep::Key(key) => match properties(node) {
            Some(fields) => fields.get(key),
            None if schema_type(node) == Some("array") => node.get("items"),
            None => None,
        },
    })
}

pub(super) fn navigate<'a>(root: &'a mut Value, path: &[ArgumentStep]) -> Option<&'a mut Value> {
    path.iter().try_fold(root, |value, step| match step {
        ArgumentStep::Index(index) => value.as_array_mut()?.get_mut(*index),
        ArgumentStep::Key(key) => value.as_object_mut()?.get_mut(key),
    })
}

/// Takes the item out of its parent, keeping the order of the rest.
pub(super) fn remove(parent: &mut Value, step: &ArgumentStep) -> bool {
    match (parent, step) {
        (Value::Array(items), ArgumentStep::Index(index)) => {
            if *index < items.len() {
                items.remove(*index);
            }
            true
        }
        (Value::Object(map), ArgumentStep::Key(key)) => {
            map.shift_remove(key);
            true
        }
        _ => false,
    }
}

pub(super) fn note(notes: &mut Vec<String>, text: String) {
    if !notes.contains(&text) {
        notes.push(text);
    }
}

/// `[name](scheme://name)` as chat interfaces write a path.
pub(super) fn unwrap_markdown_link(value: &str) -> Option<String> {
    let inner = fl_base::strings::trim(value)
        .strip_prefix('[')?
        .strip_suffix(')')?;
    let (label, target) = inner.split_once("](")?;
    if label.is_empty() || label.contains(']') || target.is_empty() || target.contains(')') {
        return None;
    }
    let target = match target.split_once("://") {
        Some((scheme, rest))
            if !scheme.is_empty() && scheme.bytes().all(|byte| byte.is_ascii_alphabetic()) =>
        {
            rest
        }
        _ => target,
    };
    let same = target == label
        || target
            .strip_suffix(label)
            .is_some_and(|head| head.ends_with('/'));
    same.then(|| target.to_owned())
}

pub(super) fn strip_optional_nulls(value: &mut Value, schema: &Value, notes: &mut Vec<String>) {
    match value {
        Value::Array(items) => {
            if let Some(items_schema) = schema.get("items") {
                for entry in items {
                    strip_optional_nulls(entry, items_schema, notes);
                }
            }
        }
        Value::Object(map) => {
            let Some(fields) = properties(schema) else {
                return;
            };
            let required = schema.get("required").and_then(Value::as_array);
            for (key, child) in fields {
                let optional = !required.is_some_and(|list| list.iter().any(|name| name == key));
                match map.get_mut(key) {
                    Some(Value::Null) if optional => {
                        map.shift_remove(key);
                        note(
                            notes,
                            format!("Dropped null `{key}`; omit optional fields instead."),
                        );
                    }
                    Some(field) => strip_optional_nulls(field, child, notes),
                    None => {}
                }
            }
        }
        _ => {}
    }
}

fn is_empty(map: &JsonObject, key: &str) -> bool {
    map.get(key).is_none_or(Value::is_null)
}

pub(super) fn apply_aliases(
    value: &mut Value,
    schema: &Value,
    tool: &str,
    notes: &mut Vec<String>,
) {
    match value {
        Value::Array(items) => {
            if let Some(items_schema) = schema.get("items") {
                for entry in items {
                    apply_aliases(entry, items_schema, tool, notes);
                }
            }
        }
        Value::Object(map) => {
            let Some(fields) = properties(schema) else {
                return;
            };
            for &(canonical, candidates) in field_aliases_for(tool, map) {
                if !fields.contains_key(canonical) || !is_empty(map, canonical) {
                    continue;
                }
                let Some(&candidate) = candidates.iter().find(|name| !is_empty(map, name)) else {
                    continue;
                };
                if let Some(found) = map.shift_remove(candidate) {
                    map.insert(canonical.to_owned(), found);
                    note(
                        notes,
                        format!(
                            "Renamed `{candidate}` to `{canonical}` for \"{tool}\". Use `{canonical}` next time."
                        ),
                    );
                }
            }
            for (key, child) in fields {
                if let Some(field) = map.get_mut(key) {
                    apply_aliases(field, child, tool, notes);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn apply_path_links(value: &mut Value, schema: &Value, notes: &mut Vec<String>) {
    match value {
        Value::Array(items) => {
            if let Some(items_schema) = schema.get("items") {
                for entry in items {
                    apply_path_links(entry, items_schema, notes);
                }
            }
        }
        Value::Object(map) => {
            for (key, child) in properties(schema).into_iter().flatten() {
                let Some(field) = map.get_mut(key) else {
                    continue;
                };
                match field {
                    Value::String(text)
                        if is_path_key(key) && schema_type(child) == Some("string") =>
                    {
                        if let Some(target) = unwrap_markdown_link(text) {
                            *text = target;
                            note(notes, format!("Stripped markdown link from `{key}`."));
                        }
                    }
                    _ => apply_path_links(field, child, notes),
                }
            }
        }
        _ => {}
    }
}

/// Renames or drops keys the schema does not know; only `rejected` ones when they are named.
pub(super) fn drop_unknown(
    value: &mut Value,
    schema: &Value,
    tool: &str,
    notes: &mut Vec<String>,
    rejected: Option<&[String]>,
) {
    if let Value::Array(items) = value {
        if let Some(items_schema) = schema.get("items") {
            for entry in items {
                drop_unknown(entry, items_schema, tool, notes, None);
            }
        }
        return;
    }
    let (Value::Object(map), Some(fields)) = (value, properties(schema)) else {
        return;
    };
    let aliases = field_aliases_for(tool, map);
    let keys = rejected.map_or_else(|| map.keys().cloned().collect(), <[String]>::to_vec);
    for key in keys {
        if let Some(child) = fields.get(&key) {
            if rejected.is_none()
                && let Some(field) = map.get_mut(&key)
            {
                drop_unknown(field, child, tool, notes, None);
            }
            continue;
        }
        let stripped = key.strip_suffix(['?', '*']);
        let target = stripped
            .filter(|name| fields.contains_key(*name) && is_empty(map, name))
            .or_else(|| {
                aliases.iter().find_map(|&(canonical, candidates)| {
                    let fits = candidates.contains(&key.as_str())
                        && fields.contains_key(canonical)
                        && is_empty(map, canonical);
                    fits.then_some(canonical)
                })
            });
        if let Some(target) = target {
            if let Some(found) = map.shift_remove(&key) {
                map.insert(target.to_owned(), found);
                note(
                    notes,
                    format!("Renamed `{key}` to `{target}` for \"{tool}\"."),
                );
            }
        } else if schema.get("additionalProperties") == Some(&Value::Bool(false))
            && map.shift_remove(&key).is_some()
        {
            note(
                notes,
                format!("Dropped unknown field `{key}` for \"{tool}\"."),
            );
        }
    }
}
