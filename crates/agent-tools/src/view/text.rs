//! What the window reported, as a nested list with the field names kept.

use serde_json::Value;

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        other => fl_base::json::stringify(other),
    }
}

pub(super) fn markdown(data: &Value) -> String {
    nested(data, 0)
}

fn nested(data: &Value, depth: usize) -> String {
    let entries: Vec<(String, &Value)> = match data {
        Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| (key.clone(), value))
            .collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value))
            .collect(),
        _ => Vec::new(),
    };
    let pad = "  ".repeat(depth);
    let lines: Vec<_> = entries
        .into_iter()
        .map(|(key, value)| match value {
            Value::Array(items)
                if items
                    .iter()
                    .all(|item| !item.is_object() && !item.is_array() && !item.is_null()) =>
            {
                let listed: Vec<_> = items.iter().map(scalar).collect();
                let listed = listed.join(", ");
                let listed = if listed.is_empty() { "none" } else { &listed };
                format!("{pad}- {key}: {listed}")
            }
            Value::Array(items) => {
                let items: Vec<_> = items.iter().map(|item| nested(item, depth + 1)).collect();
                format!("{pad}- {key}:\n{}", items.join("\n"))
            }
            Value::Object(_) => format!("{pad}- {key}:\n{}", nested(value, depth + 1)),
            other => format!("{pad}- {key}: {}", scalar(other)),
        })
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn keeps_names_and_lists() {
        let data = json!({"a": 1, "list": ["x", "y"], "none": [], "items": [{"id": "s"}]});
        assert_eq!(
            super::markdown(&data),
            "- a: 1\n- list: x, y\n- none: none\n- items:\n  - id: s"
        );
    }
}
