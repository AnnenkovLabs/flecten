//! Answers of `tsserver` in the shapes of the language server protocol, and the request for each.

use std::path::Path;

use fl_ports::{DiagnosticItem, DiagnosticSeverity};
use serde_json::{Map, Value, json};

use crate::peer::file_uri;

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn range(start: &Value) -> Value {
    let zero_based = |key: &str| start[key].as_u64().unwrap_or(1).saturating_sub(1);
    json!({"start": {"line": zero_based("line"), "character": zero_based("offset")}})
}

fn uri(file: &str) -> String {
    file_uri(Path::new(file))
}

fn locations(raw: &Value) -> Value {
    list(raw)
        .iter()
        .filter_map(|item| {
            let file = item["file"].as_str()?;
            Some(json!({"uri": uri(file), "range": range(&item["start"])}))
        })
        .collect()
}

fn symbol(node: &Value) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), node["text"].as_str().unwrap_or("").into());
    if let Some(kind) = node["kind"].as_str() {
        out.insert("detail".into(), kind.into());
    }
    out.insert("range".into(), range(&node["spans"][0]["start"]));
    let children: Vec<Value> = list(&node["childItems"])
        .iter()
        .filter(|child| child.is_object())
        .map(symbol)
        .collect();
    if !children.is_empty() {
        out.insert("children".into(), children.into());
    }
    Value::Object(out)
}

fn navigation_tree(raw: &Value) -> Value {
    if !raw.is_object() {
        return json!([]);
    }
    match raw["childItems"].as_array() {
        Some(children) if raw["text"] == "<global>" => children
            .iter()
            .filter(|child| child.is_object())
            .map(symbol)
            .collect(),
        _ => Value::Array(vec![symbol(raw)]),
    }
}

fn navigation_matches(raw: &Value) -> Value {
    list(raw)
        .iter()
        .filter_map(|entry| {
            let (name, file) = (entry["name"].as_str()?, entry["file"].as_str()?);
            let location = json!({"uri": uri(file), "range": range(&entry["start"])});
            Some(json!({"name": name, "location": location}))
        })
        .collect()
}

/// The `tsserver` command and arguments for a protocol method; `None` when it has none.
pub(crate) fn request(
    method: &str,
    file: &str,
    params: &Map<String, Value>,
) -> Option<(&'static str, Value)> {
    let one_based = |key: &str| {
        let position = params
            .get("position")
            .and_then(|position| position.get(key));
        position
            .and_then(Value::as_u64)
            .map_or(1, |value| value + 1)
    };
    let at = || json!({"file": file, "line": one_based("line"), "offset": one_based("character")});
    Some(match method {
        "textDocument/definition" => ("definition", at()),
        "textDocument/implementation" => ("implementation", at()),
        "textDocument/references" => ("references", at()),
        "textDocument/hover" => ("quickinfo", at()),
        "textDocument/documentSymbol" => ("navtree", json!({"file": file})),
        "workspace/symbol" => {
            let query = params.get("query").and_then(Value::as_str).unwrap_or("");
            let args = json!({"searchValue": query, "file": file, "maxResultCount": 80});
            ("navto", args)
        }
        _ => return None,
    })
}

/// The body of the response to `command` as the protocol gives it.
pub(crate) fn response(command: &str, body: &Value) -> Value {
    match command {
        "definition" | "implementation" => locations(body),
        "references" => locations(&body["refs"]),
        "quickinfo" => {
            let Some(display) = body["displayString"].as_str() else {
                return Value::Null;
            };
            let documentation = body["documentation"]
                .as_str()
                .filter(|text| !text.is_empty())
                .map_or_else(String::new, |text| format!("\n\n{text}"));
            json!({"contents": {"value": format!("```ts\n{display}\n```{documentation}")}})
        }
        "navtree" => navigation_tree(body),
        _ => navigation_matches(body),
    }
}

/// The errors among the diagnostics of a response.
pub(crate) fn errors(file: &str, body: &Value) -> Vec<DiagnosticItem> {
    list(body)
        .iter()
        .filter(|entry| entry["category"] == "error")
        .filter_map(|entry| {
            let position = |key: &str| entry["start"][key].as_u64().unwrap_or(1) as u32;
            Some(DiagnosticItem {
                file: file.to_owned(),
                line: position("line"),
                column: position("offset"),
                severity: None::<DiagnosticSeverity>,
                code: entry["code"].as_u64().map(|code| format!("TS{code}")),
                source: Some("tsserver".into()),
                message: entry["text"].as_str()?.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_positions_and_keeps_errors_only() {
        let body = json!([
            {"category": "error", "code": 2304, "text": "no x", "start": {"line": 2, "offset": 3}},
            {"category": "suggestion", "text": "unused"},
        ]);
        let found = errors("/a.ts", &body);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code.as_deref(), Some("TS2304"));
        assert_eq!((found[0].line, found[0].column), (2, 3));

        let tree = json!({"text": "<global>", "childItems": [{"text": "f", "kind": "function",
            "spans": [{"start": {"line": 4, "offset": 1}}]}]});
        assert_eq!(
            response("navtree", &tree),
            json!([{"name": "f", "detail": "function",
                "range": {"start": {"line": 3, "character": 0}}}])
        );
        let params = json!({"position": {"line": 0, "character": 4}});
        let (command, args) =
            request("textDocument/hover", "/a.ts", params.as_object().unwrap()).unwrap();
        assert_eq!(command, "quickinfo");
        assert_eq!(args, json!({"file": "/a.ts", "line": 1, "offset": 5}));
    }
}
