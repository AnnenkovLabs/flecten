use serde_json::{Value, json};

use super::{JsonObject, stringify};

/// The value that a `#/a/b` reference names inside `root`.
pub fn json_pointer<'a>(reference: &str, root: &'a Value) -> Option<&'a Value> {
    reference
        .strip_prefix("#/")?
        .split('/')
        .try_fold(root, |current, part| {
            current
                .as_object()?
                .get(&part.replace("~1", "/").replace("~0", "~"))
        })
}

/// Merges top-level `anyOf`, `oneOf` and `allOf` variants of objects into one `object` schema, so
/// every provider accepts a tool whose arguments are a union. Other schemas come back unchanged.
/// `root` resolves references; without one the schema is its own root.
pub fn flatten_root_object(schema: &JsonObject, root: Option<&Value>) -> JsonObject {
    if !["anyOf", "oneOf", "allOf"]
        .iter()
        .any(|key| schema.get(*key).is_some_and(Value::is_array))
    {
        return schema.clone();
    }
    let own = Value::Object(schema.clone());
    let mut expansion = Expansion {
        root: root.unwrap_or(&own),
        left: Expansion::MAX_VARIANTS,
    };
    let variants = expansion.expand(&own, 0).unwrap_or_default();
    if variants.is_empty() {
        return schema.clone();
    }

    let mut buckets: Vec<(&str, Vec<&Value>)> = Vec::new();
    for (name, property) in variants.iter().filter_map(properties).flatten() {
        match buckets.iter_mut().find(|(known, _)| known == name) {
            Some((_, bucket)) => bucket.push(property),
            None => buckets.push((name, vec![property])),
        }
    }
    let properties: JsonObject = buckets
        .into_iter()
        .map(|(name, bucket)| (name.to_owned(), merge_properties(&bucket)))
        .collect();
    let mut required = required(&variants[0]);
    required.retain(|name| {
        variants
            .iter()
            .all(|variant| self::required(variant).contains(name))
    });
    dedup(&mut required);

    let mut output = schema.clone();
    for key in ["anyOf", "oneOf", "allOf"] {
        output.shift_remove(key);
    }
    output.insert("type".into(), json!("object"));
    output.insert("properties".into(), Value::Object(properties));
    if required.is_empty() {
        output.shift_remove("required");
    } else {
        output.insert("required".into(), json!(required));
    }
    let mut additional = variants
        .iter()
        .filter_map(|variant| variant.get("additionalProperties"));
    if let Some(open) = additional.rfind(|value| **value != Value::Bool(false)) {
        output.insert("additionalProperties".into(), open.clone());
    }
    if variants
        .iter()
        .any(|variant| variant.contains_key("patternProperties"))
    {
        output.insert("patternProperties".into(), json!({}));
    }
    if variants
        .iter()
        .any(|variant| variant.contains_key("unevaluatedProperties"))
    {
        output.insert("unevaluatedProperties".into(), json!(true));
    }
    output
}

fn properties(schema: &JsonObject) -> Option<&JsonObject> {
    schema.get("properties")?.as_object()
}

fn required(schema: &JsonObject) -> Vec<&str> {
    let names = schema.get("required").and_then(Value::as_array);
    names
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn dedup(names: &mut Vec<&str>) {
    let mut seen = std::collections::HashSet::new();
    names.retain(|name| seen.insert(*name));
}

/// Follows `$ref`; keys beside the reference win over those of its target. A reference that leads
/// back to itself ends there.
fn resolve(node: &JsonObject, root: &Value, seen: &mut Vec<String>) -> JsonObject {
    let Some(reference) = node.get("$ref").and_then(Value::as_str) else {
        return node.clone();
    };
    let target = json_pointer(reference, root).and_then(Value::as_object);
    let Some(target) = target.filter(|_| seen.iter().all(|known| known != reference)) else {
        return node.clone();
    };
    seen.push(reference.to_owned());
    let mut merged = resolve(target, root, seen);
    let beside = node.iter().filter(|(key, _)| *key != "$ref");
    merged.extend(beside.map(|(key, value)| (key.clone(), value.clone())));
    merged
}

/// Finds every object that a schema allows, or nothing when one of them is not an object.
struct Expansion<'a> {
    root: &'a Value,
    /// Unions can contain themselves or multiply each other: past this work the schema stays as it
    /// is.
    left: usize,
}

impl Expansion<'_> {
    const MAX_DEPTH: usize = 32;
    const MAX_VARIANTS: usize = 10_000;

    fn expand(&mut self, raw: &Value, depth: usize) -> Option<Vec<JsonObject>> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        let mut rest = resolve(raw.as_object()?, self.root, &mut Vec::new());
        let all_of = list(rest.shift_remove("allOf"));
        let any_of = list(rest.shift_remove("anyOf"));
        let one_of = list(rest.shift_remove("oneOf"));
        let mut variants = vec![rest];

        for branch in all_of.iter().flatten() {
            let next = self.expand(branch, depth + 1)?;
            variants = self.product(&variants, &next)?;
        }
        if let Some(union) = any_of.or(one_of).filter(|union| !union.is_empty()) {
            let mut collected = Vec::new();
            for branch in union.iter().filter(|branch| branch["type"] != "null") {
                let next = self.expand(branch, depth + 1)?;
                collected.extend(self.product(&variants, &next)?);
            }
            variants = collected;
        }
        let is_object =
            |variant: &JsonObject| is_type(variant, "object") || properties(variant).is_some();
        (!variants.is_empty() && variants.iter().all(is_object)).then_some(variants)
    }

    fn product(&mut self, left: &[JsonObject], right: &[JsonObject]) -> Option<Vec<JsonObject>> {
        self.left = self.left.checked_sub(left.len() * right.len())?;
        Some(
            left.iter()
                .flat_map(|left| right.iter().map(|right| merge_objects(left, right)))
                .collect(),
        )
    }
}

fn list(value: Option<Value>) -> Option<Vec<Value>> {
    match value {
        Some(Value::Array(items)) => Some(items),
        _ => None,
    }
}

fn is_type(schema: &JsonObject, name: &str) -> bool {
    schema.get("type").is_some_and(|known| known == name)
}

fn merge_objects(base: &JsonObject, next: &JsonObject) -> JsonObject {
    let mut output = base.clone();
    for (key, value) in next {
        let merged = match (key.as_str(), value) {
            ("properties", Value::Object(added)) => {
                let mut all = properties(&output).cloned().unwrap_or_default();
                all.extend(
                    added
                        .iter()
                        .map(|(name, schema)| (name.clone(), schema.clone())),
                );
                Value::Object(all)
            }
            ("required", Value::Array(_)) => {
                let mut names = required(&output);
                names.extend(required(next));
                dedup(&mut names);
                json!(names)
            }
            ("additionalProperties", _) => match output.get(key) {
                Some(known) if *known != Value::Bool(false) => known.clone(),
                _ => value.clone(),
            },
            _ => value.clone(),
        };
        output.insert(key.clone(), merged);
    }
    output
}

fn literals(schema: &Value) -> Option<Vec<&str>> {
    if let Some(value) = schema.get("const").and_then(Value::as_str) {
        return Some(vec![value]);
    }
    let values = schema
        .get("enum")?
        .as_array()
        .filter(|values| !values.is_empty())?;
    values.iter().map(Value::as_str).collect()
}

/// One schema for a property that the variants describe differently: a common list of literals when
/// all of them are literals, else `anyOf`.
fn merge_properties(schemas: &[&Value]) -> Value {
    let mut unique: Vec<(String, &Value)> = Vec::new();
    for schema in schemas {
        let text = stringify(schema);
        if unique.iter().all(|(known, _)| *known != text) {
            unique.push((text, schema));
        }
    }
    if let [(_, only)] = unique.as_slice() {
        return (*only).clone();
    }
    let lists: Option<Vec<_>> = unique.iter().map(|(_, schema)| literals(schema)).collect();
    let Some(lists) = lists else {
        return json!({ "anyOf": unique.iter().map(|(_, schema)| *schema).collect::<Vec<_>>() });
    };
    let mut values = lists.concat();
    dedup(&mut values);
    let mut merged = json!({ "type": "string", "enum": values });
    let description = unique
        .iter()
        .find_map(|(_, schema)| schema.get("description").and_then(Value::as_str));
    if let Some(description) = description.filter(|text| !text.is_empty()) {
        merged["description"] = json!(description);
    }
    merged
}
