use fl_delegation::subagents::{builtin_subagent_specs, parse_subagent_result};
use fl_events::approval::{PermissionAction, PermissionPolicy};
use fl_events::subagent::SubagentSpec;
use serde_json::{Value, json};

use crate::support::spec;

fn builtin(id: &str) -> SubagentSpec {
    builtin_subagent_specs()
        .into_iter()
        .find(|kind| kind.id == id)
        .expect("a built-in kind")
}

fn refusal(kind: &SubagentSpec, value: Value) -> String {
    parse_subagent_result(kind, &value.to_string())
        .unwrap_err()
        .message
}

#[test]
fn an_invalid_result_tells_the_model_every_field_to_repair() {
    let explore = builtin("explore");
    let error = refusal(&explore, json!({}));
    let start = "Subagent \"explore\" returned an invalid result: ";
    assert!(error.starts_with(start), "{error}");
    assert!(error.contains("summary: Invalid input: expected string, received undefined"));
    assert!(error.contains("; files: Invalid input: expected array, received undefined"));
    let wrong = json!({
        "summary": "", "files": "a", "findings": [1], "openQuestions": null, "more": 1, "zed": 1,
    });
    let error = refusal(&explore, wrong);
    for part in [
        "summary: Too small: expected string to have >=1 characters",
        "files: Invalid input: expected array, received string",
        "findings.0: Invalid input: expected string, received number",
        "openQuestions: Invalid input: expected array, received null",
        "Unrecognized keys: \"more\", \"zed\"",
    ] {
        assert!(error.contains(part), "{part} is not in {error}");
    }
    let array = refusal(&explore, json!([]));
    assert_eq!(
        array,
        format!("{start}Invalid input: expected object, received array")
    );
    let text = parse_subagent_result(&explore, "plain text")
        .unwrap_err()
        .message;
    assert_eq!(
        text,
        "Subagent \"explore\" returned text that is not valid JSON."
    );
}

#[test]
fn a_kind_that_ignores_unknown_fields_drops_them_and_fills_defaults() {
    let result_schema = json!({
        "type": "object",
        "properties": {
            "note": {"type": "string", "default": "none"},
            "items": {"type": "array", "items": {
                "type": "object",
                "properties": {"line": {"type": "integer"}},
                "required": ["line"],
                "additionalProperties": false,
            }},
        },
        "required": ["note", "items"],
        "additionalProperties": false,
    });
    let strict = SubagentSpec {
        result_schema,
        ..spec("scout")
    };
    let loose = SubagentSpec {
        ignores_unknown_fields: true,
        ..strict.clone()
    };
    let given = json!({"items": [{"line": 1, "extra": 2}], "other": 3});
    let read = parse_subagent_result(&loose, &given.to_string()).unwrap();
    assert_eq!(read, json!({"items": [{"line": 1}], "note": "none"}));
    assert!(refusal(&strict, given).contains("items.0: Unrecognized key: \"extra\""));
}

#[test]
fn only_the_implementer_of_the_built_in_kinds_writes() {
    let writes = |id: &str| {
        let rules = builtin(id).permissions;
        let rule = rules
            .into_iter()
            .find(|rule| rule.action == PermissionAction::Write);
        rule.map(|rule| rule.policy)
    };
    assert_eq!(writes("explore"), Some(PermissionPolicy::Deny));
    assert_eq!(writes("review"), Some(PermissionPolicy::Deny));
    assert_ne!(writes("implement"), Some(PermissionPolicy::Deny));
}
