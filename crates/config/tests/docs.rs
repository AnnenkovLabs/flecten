//! What docs/EXTENSIONS.md and docs/SECURITY.md promise about the settings.

use fl_config::parse_config;
use fl_events::approval::PermissionPolicy;
use serde_json::{Value, json};

/// Whether each key of the example is a setting that the program knows.
fn unknown_keys(example: &Value, settings: &Value, path: &str, unknown: &mut Vec<String>) {
    match (example, settings) {
        (Value::Object(example), Value::Object(settings)) => {
            for (key, value) in example {
                let path = format!("{path}.{key}");
                match settings.get(key) {
                    Some(known) => unknown_keys(value, known, &path, unknown),
                    None => unknown.push(path),
                }
            }
        }
        (Value::Array(example), Value::Array(settings)) => {
            for (value, known) in example.iter().zip(settings) {
                unknown_keys(value, known, path, unknown);
            }
        }
        _ => {}
    }
}

#[test]
fn the_documented_examples_are_valid_settings() {
    let text = include_str!("../../../docs/EXTENSIONS.md").replace("\r\n", "\n");
    let examples: Vec<Value> = text
        .split("```json\n")
        .skip(1)
        .map(|rest| rest.split("```").next().unwrap_or_default())
        .map(|example| serde_json::from_str(example).unwrap())
        .collect();
    assert!(!examples.is_empty());
    for mut example in examples {
        example["provider"] = json!("p");
        example["model"] = json!("m");
        example["providers"] =
            json!({ "p": { "protocol": "openai-chat", "baseUrl": "https://p.test" } });
        let settings = parse_config(example.clone()).unwrap();
        let mut unknown = Vec::new();
        unknown_keys(&example, &json!(settings), "$", &mut unknown);
        assert_eq!(unknown, Vec::<String>::new());
    }
}

#[test]
fn the_defaults_are_as_safe_as_documented() {
    let base = json!({
        "provider": "p", "model": "m",
        "providers": { "p": { "protocol": "openai-chat", "baseUrl": "https://p.test" } },
    });
    let config = parse_config(base.clone()).unwrap();
    assert_eq!(
        (config.sandbox.enabled, config.sandbox.allow_network),
        (!cfg!(windows), true)
    );
    assert_eq!(config.permissions.network, PermissionPolicy::Allow);
    assert_eq!(config.permissions.mcp, PermissionPolicy::Allow);
    assert_eq!(config.permissions.external_path, PermissionPolicy::Ask);
    assert!(config.mcp.servers.is_empty());
    let hooks = json!(config.hooks);
    let hooks = hooks.as_object().unwrap();
    assert!(
        hooks
            .values()
            .all(|list| list.as_array().is_none_or(Vec::is_empty)),
        "{hooks:?}"
    );

    let with = |hook: Value| {
        let mut input = base.clone();
        input["hooks"] = json!({ "preToolUse": [hook] });
        input["mcp"] = json!({ "servers": { "docs": { "command": "true" } } });
        parse_config(input)
    };
    let config = json!(with(json!({ "command": "true" })).unwrap());
    assert_eq!(config["hooks"]["preToolUse"][0]["timeoutMs"], 10_000);
    assert_eq!(config["mcp"]["servers"]["docs"]["timeoutMs"], 60_000);
    assert!(with(json!({ "command": "true", "timeoutMs": 60_001 })).is_err());
}
