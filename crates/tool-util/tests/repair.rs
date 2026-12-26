use fl_ports::{ArgumentIssue, ArgumentStep, ToolSpec};
use fl_tool_util::{repair_tool_input, resolve_tool_alias};
use serde_json::{Value, json};

/// Required fields and types of a schema, which is what these cases turn on.
fn walk(value: &Value, schema: &Value, path: &mut Vec<ArgumentStep>, out: &mut Vec<ArgumentIssue>) {
    let fits = match schema["type"].as_str() {
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        Some("integer" | "number") => value.is_number(),
        _ => true,
    };
    let issue = |path: &[ArgumentStep], message: &str| ArgumentIssue {
        path: path.to_vec(),
        message: message.to_owned(),
        unknown_keys: Vec::new(),
    };
    if !fits {
        out.push(issue(path, "Invalid input"));
        return;
    }
    for name in schema["required"].as_array().into_iter().flatten() {
        let name = name.as_str().unwrap();
        if value.get(name).is_none() {
            path.push(ArgumentStep::Key(name.to_owned()));
            out.push(issue(path, "Required"));
            path.pop();
        }
    }
    for (name, child) in schema["properties"].as_object().into_iter().flatten() {
        if let Some(field) = value.get(name) {
            path.push(ArgumentStep::Key(name.clone()));
            walk(field, child, path, out);
            path.pop();
        }
    }
}

fn repair(tool: &str, raw: Value) -> fl_tool_util::RepairedInput {
    let file = format!(
        "{}/../../schemas/tools/{tool}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let spec = ToolSpec::parse(&std::fs::read_to_string(file).unwrap()).unwrap();
    let schema = Value::Object((*spec.parameters).clone());
    repair_tool_input(&spec, raw, &|value| {
        let mut issues = Vec::new();
        walk(value, &schema, &mut Vec::new(), &mut issues);
        if issues.is_empty() {
            Ok(())
        } else {
            Err(issues)
        }
    })
}

fn repaired(tool: &str, raw: Value) -> Value {
    let result = repair(tool, raw);
    assert_eq!(result.correction, None);
    Value::Object(result.input)
}

#[test]
fn renames_aliases_and_drops_nulls() {
    let result = repair("read", json!({"file_path": "src/a.ts", "offset": null}));
    assert_eq!(Value::Object(result.input), json!({"path": "src/a.ts"}));
    assert_eq!(
        result.notes,
        [
            "Dropped null `offset`; omit optional fields instead.",
            "Renamed `file_path` to `path` for \"read\". Use `path` next time."
        ]
    );
    let grep = repaired(
        "grep",
        json!({"query": "x", "file_path": "src", "head_limit": "50", "multi_line": "true"}),
    );
    assert_eq!(
        grep,
        json!({"pattern": "x", "path": "src", "maxResults": 50, "multiline": true})
    );
    assert_eq!(
        repaired("bash", json!({"command": "ls", "timeout": 30})),
        json!({"command": "ls", "timeoutMs": 30})
    );
}

#[test]
fn repairs_shapes() {
    assert_eq!(
        repaired(
            "done",
            json!({"summary": "d", "evidence": "[\"a\", \"b\"]"})
        ),
        json!({"summary": "d", "evidence": ["a", "b"]})
    );
    assert_eq!(
        repaired("done", json!({"summary": "d", "evidence": "bun test"})),
        json!({"summary": "d", "evidence": ["bun test"]})
    );
    for raw in [
        json!("src/a.ts"),
        json!("{\"path\": \"src/a.ts\""),
        json!("\"{\\\"path\\\": \\\"src/a.ts\\\"}\""),
        json!([{"path": "src/a.ts"}]),
        json!({"path": "[src/a.ts](http://src/a.ts)"}),
    ] {
        assert_eq!(repaired("read", raw), json!({"path": "src/a.ts"}));
    }
    let content = "[\"a\", \"b\"]";
    assert_eq!(
        repaired("write", json!({"path": "a.json", "content": content}))["content"],
        content
    );
}

#[test]
fn tells_what_is_missing() {
    let result = repair("write", json!({"path": "a.ts", "file": "b"}));
    let correction = result.correction.unwrap();
    assert!(correction.starts_with("Invalid arguments for tool \"write\". Fix them and retry.\n"));
    assert!(correction.contains("Received fields: path, file"));
    assert!(correction.ends_with("Send the complete call again in the schema above."));
    let list = repair("write", json!([1, 2])).correction.unwrap();
    assert!(list.ends_with("expected a JSON object, received array."));
}

#[test]
fn resolves_tool_names() {
    let known = |name: &str| matches!(name, "read" | "bash");
    assert_eq!(resolve_tool_alias("Read_File", &known), "read");
    assert_eq!(resolve_tool_alias("shell", &known), "bash");
    assert_eq!(resolve_tool_alias("rg", &known), "rg");
}

#[test]
fn words_for_a_worker_go_where_its_operation_reads_them() {
    for (raw, input) in [
        (
            json!({"operation": "steer", "prompt": "darker"}),
            json!({"operation": "steer", "message": "darker"}),
        ),
        (
            json!({"op": "steer", "instructions": "short"}),
            json!({"operation": "steer", "message": "short"}),
        ),
        (
            json!({"operation": "start", "prompt": "build"}),
            json!({"operation": "start", "task": "build"}),
        ),
        (
            json!({"operation": "start", "instructions": "ship"}),
            json!({"operation": "start", "task": "ship"}),
        ),
    ] {
        assert_eq!(repaired("worker", raw), input);
    }
}
