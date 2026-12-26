use fl_events::Command;
use fl_events::memory::{MemoryForget, MemoryPriority};
use fl_events::memory_command::{MemoryCandidate, MemoryCommand};
use fl_events::page_command::{ActivePage, PageCommand, PageKind, PageRead};
use fl_events::provider::{ModelEvent, StructuredOutputFormat};
use serde_json::{Value, json};

fn page(value: Value) -> Result<PageCommand, String> {
    PageCommand::parse(value).map_err(|issue| issue.to_string())
}

#[test]
fn a_page_command_without_op_compacts() {
    let empty = PageCommand::Compact {
        focus: None,
        title: None,
        report: None,
        final_result: None,
    };
    assert_eq!(page(json!({})), Ok(empty.clone()));
    assert_eq!(page(json!({ "op": null, "summary": null })), Ok(empty));
    let command = page(json!({ "focus": " tests " })).unwrap();
    assert!(matches!(command, PageCommand::Compact { focus: Some(focus), .. } if focus == "tests"));
    let command =
        page(json!({ "summary": "s", "evidence": [" e "], "next": "n", "finalResult": "z" }))
            .unwrap();
    assert_eq!(command.report().unwrap().evidence, ["e"]);
    let error = page(json!({ "summary": "s" })).unwrap_err();
    assert_eq!(
        error,
        "Supply either no report fields (to summarize in-context) or all of summary, evidence, and next."
    );
    assert!(page(json!({ "title": "t", "page": 1 })).is_err());
}

#[test]
fn page_commands_are_checked() {
    let begin = PageCommand::Begin(ActivePage {
        title: "T".into(),
        objective: "O".into(),
    });
    assert_eq!(
        page(json!({ "op": "begin", "title": " T ", "objective": "O" })),
        Ok(begin)
    );
    assert_eq!(page(json!({ "op": "list" })), Ok(PageCommand::List));
    let read = PageRead {
        page: 2,
        kind: Some(PageKind::Transcript),
        offset: Some(1),
        limit: Some(2000),
    };
    assert_eq!(
        page(json!({ "op": "read", "page": 2, "kind": "transcript", "offset": 1, "limit": 2000 })),
        Ok(PageCommand::Read(read))
    );
    let report = json!({ "op": "block", "summary": "s", "evidence": ["e"], "next": "n" });
    assert!(page(report).unwrap().report().is_some());
    for wrong in [
        json!({ "op": "list", "page": 1 }),
        json!({ "op": "read", "page": 0 }),
        json!({ "op": "read", "page": 1, "limit": 2001 }),
        json!({ "op": "search", "query": "" }),
        json!({ "op": "complete", "summary": "s", "evidence": [], "next": "n" }),
        json!({ "op": "rewind", "summary": " ", "next": "n" }),
        json!({ "op": "erase" }),
        json!("compact"),
    ] {
        assert!(page(wrong.clone()).is_err(), "{wrong}");
    }
}

fn candidate() -> Value {
    json!({
        "key": "project/build", "summary": " Use bun ", "content": "Use bun", "reason": "Said so",
        "evidence": [{ "role": "user", "quote": "always use bun" }],
    })
}

fn with(mut value: Value, fields: Value) -> Value {
    value
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    value
}

#[test]
fn a_new_memory_gets_defaults_and_an_update_must_name_them() {
    let save = |fields: Value| {
        MemoryCommand::parse(with(
            with(candidate(), json!({ "operation": "save" })),
            fields,
        ))
    };
    let Ok(MemoryCommand::Save(saved)) = save(json!({ "expiresAt": "2027-01-01T00:00:00+02:00" }))
    else {
        panic!()
    };
    assert_eq!(
        (saved.kind.as_str(), saved.priority, saved.expected_revision),
        ("context", MemoryPriority::Normal, 0)
    );
    assert_eq!(saved.summary, "Use bun");
    let error = save(json!({ "expectedRevision": 2, "kind": "lesson" }))
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        "For an update, read the current record and include both kind and priority."
    );
    assert!(
        save(json!({ "expectedRevision": 2, "kind": "lesson", "priority": "critical" })).is_ok()
    );
    for wrong in [
        json!({ "key": "/x" }),
        json!({ "key": "Ключ" }),
        json!({ "kind": "9x" }),
        json!({ "expiresAt": "tomorrow" }),
        json!({ "expiresAt": "2027-01-01T00:00:00+24:00" }),
        json!({ "evidence": [] }),
        json!({ "evidence": [{ "role": "user", "quote": "short" }] }),
        json!({ "cues": vec!["x"; 9] }),
        json!({ "color": "red" }),
    ] {
        assert!(save(wrong.clone()).is_err(), "{wrong}");
    }
    assert!(MemoryCandidate::parse(candidate()).is_err());
    let full = json!({ "kind": "lesson", "priority": "normal", "expectedRevision": 0 });
    assert!(MemoryCandidate::parse(with(candidate(), full)).is_ok());
}

#[test]
fn memory_commands_are_checked() {
    let parse = |value: Value| MemoryCommand::parse(value).map_err(|issue| issue.to_string());
    assert_eq!(
        parse(json!({ "operation": "read", "id": "a" })),
        Ok(MemoryCommand::Read {
            ids: vec!["a".into()]
        })
    );
    assert_eq!(
        parse(json!({ "operation": "read" })).unwrap_err(),
        "Choose id or ids"
    );
    assert_eq!(
        parse(json!({ "operation": "read", "id": "a", "ids": ["b"] })).unwrap_err(),
        "Choose id or ids"
    );
    assert_eq!(
        parse(json!({ "operation": "reconcile" })).unwrap_err(),
        "Provide save or forget operations"
    );
    assert_eq!(
        parse(json!({ "operation": "sources" })),
        Ok(MemoryCommand::Sources)
    );
    assert!(parse(json!({ "operation": "sources", "id": "a" })).is_err());
    let forget = MemoryForget {
        id: "a".into(),
        expected_revision: 1,
    };
    let value = json!({ "operation": "forget", "id": "a", "expectedRevision": 1 });
    assert_eq!(
        parse(value.clone()),
        Ok(MemoryCommand::Forget(forget.clone()))
    );
    assert!(MemoryCommand::parse_read(value).is_err());
    assert!(MemoryCommand::parse_read(json!({ "operation": "topics", "cursor": 3 })).is_ok());
    assert_eq!(
        parse(json!({ "operation": "topics", "cursor": 3.0 })),
        Ok(MemoryCommand::Topics { cursor: Some(3) })
    );
    let both = json!({ "operation": "reconcile", "save": [candidate()], "forget": [{ "id": "a", "expectedRevision": 1 }] });
    assert!(
        matches!(parse(both), Ok(MemoryCommand::Reconcile { save, forget: gone }) if save.len() == 1 && gone == [forget])
    );
}

#[test]
fn answers_to_waiting_tools_are_told_apart() {
    let dismiss = Command::QuestionDismiss {
        id: "q".into(),
        note: None,
    };
    assert!(dismiss.is_waiter() && !Command::Status.is_waiter());
    assert_eq!(dismiss.name(), "question.dismiss");
}

#[test]
fn model_events_and_formats_keep_their_fields() {
    for line in [
        r#"{"type":"usage","provider":"p","input":1,"output":2,"cached":0,"cacheWrite":3}"#,
        r#"{"type":"tool_call","id":"c","name":"read","args":null,"extraContent":null}"#,
        r#"{"type":"tool_call_progress","index":0,"delta":"{"}"#,
        r#"{"type":"done","reason":"tool_use"}"#,
    ] {
        let event: ModelEvent = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_string(&event).unwrap(), line);
    }
    let format: StructuredOutputFormat = serde_json::from_value(json!({ "schema": {} })).unwrap();
    assert_eq!((format.name.as_str(), format.strict), ("output", true));
}
