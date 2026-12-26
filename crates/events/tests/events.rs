use fl_base::json::parse_as;
use fl_events::event::{EVENT_TYPES, ErrorEvent, EventKind};
use fl_events::storage::EventEnvelope;
use fl_events::{Event, RunResult};
use fl_events::{ToolCall, ToolResult, tool};
use serde_json::{Value, json};

/// One line for each type, with every field, in the order the core writes them.
const EVERY_EVENT: &str = include_str!("events.jsonl");

fn text(event: &Event) -> String {
    serde_json::to_string(event).unwrap()
}

#[test]
fn every_event_comes_back_byte_for_byte() {
    let mut names = Vec::new();
    for line in EVERY_EVENT.lines() {
        let event: Event = parse_as(line).unwrap_or_else(|error| panic!("{error}: {line}"));
        assert_eq!(text(&event), line);
        assert_eq!(event.session(), Some("s1"));
        let value: Value = serde_json::from_str(line).unwrap();
        assert_eq!(event.name(), value["type"]);
        assert_eq!(
            Event::parse(value).unwrap_or_else(|issue| panic!("{issue}: {line}")),
            event
        );
        names.push(event.name().to_owned());
    }
    names.sort();
    let mut known: Vec<&str> = EVENT_TYPES.to_vec();
    known.sort_unstable();
    assert_eq!(names, known);
}

#[test]
fn the_type_and_the_session_may_stand_anywhere() {
    let event: Event =
        parse_as(r#"{"text":"a","sessionId":"s","extra":[1],"type":"message.delta"}"#).unwrap();
    assert_eq!(
        event,
        Event::new("s", EventKind::MessageDelta { text: "a".into() })
    );
    let event: Event =
        parse_as(r#"{"type":"message.delta","text":"a","more":{"x":1},"session\u0049d":"s"}"#)
            .unwrap();
    assert_eq!(
        text(&event),
        r#"{"type":"message.delta","sessionId":"s","text":"a"}"#
    );
}

#[test]
fn an_event_of_a_newer_version_stays_as_it_is() {
    for line in [
        r#"{"type":"hologram.shown","sessionId":"s","z":1.50,"a":{"b":[null,1e21]}}"#,
        r#"{"sessionId":"s","n":1,"type":"hologram.shown"}"#,
        r#"{"type":"worker.event","sessionId":"s","event":{"type":"hologram.shown","sessionId":"w","x":true}}"#,
    ] {
        let event: Event = parse_as(line).unwrap();
        assert_eq!(event.session_id, "s");
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            serde_json::from_str::<Value>(line).unwrap()
        );
        assert_eq!(text(&parse_as(&text(&event)).unwrap()), text(&event));
    }
    let event: Event = parse_as(r#"{"type":"hologram.shown","b":1,"a":2}"#).unwrap();
    assert_eq!((event.name(), event.session()), ("hologram.shown", None));
    assert_eq!(text(&event), r#"{"type":"hologram.shown","b":1,"a":2}"#);
}

#[test]
fn only_an_error_may_have_no_session() {
    let error: Event = parse_as(r#"{"type":"error","code":"io","message":"No"}"#).unwrap();
    assert_eq!(error.session(), None);
    assert_eq!(
        text(&error),
        r#"{"type":"error","code":"io","message":"No"}"#
    );
    let made = ErrorEvent {
        code: "io".into(),
        message: "No".into(),
        ..ErrorEvent::default()
    };
    assert_eq!(error, Event::new("", made.into()));
    for line in [
        r#"{"type":"guard.stuck"}"#,
        r#"{"sessionId":"s"}"#,
        r#"{"type":7}"#,
        "[]",
        "\"x\"",
    ] {
        assert!(parse_as::<Event>(line).is_err(), "{line}");
    }
}

#[test]
fn journals_of_older_versions_are_read() {
    let kind = |line: &str| {
        parse_as::<Event>(line)
            .unwrap_or_else(|error| panic!("{error}: {line}"))
            .kind
    };
    let EventKind::Budget { budget } = kind(r#"{"type":"budget","sessionId":"s","budget":null}"#)
    else {
        panic!()
    };
    assert_eq!(budget.spent.tokens, 0);
    let line =
        r#"{"type":"budget","sessionId":"s","budget":{"spent":{"tokens":10.4,"costUsd":null}}}"#;
    let EventKind::Budget { budget } = kind(line) else {
        panic!()
    };
    assert_eq!((budget.spent.tokens, budget.spent.cost_usd), (10, None));
    let line = r#"{"type":"job.started","sessionId":"s","job":{"id":"j","command":"x","status":"running","exitCode":null,"durationMs":0.5}}"#;
    let EventKind::JobStarted { job } = kind(line) else {
        panic!()
    };
    assert_eq!((job.cwd.as_str(), job.duration_ms), ("", 0.5));
    let line = r#"{"type":"approval.requested","sessionId":"s","approval":{"id":"a","tool":"bash","expiresAt":5,"new":1}}"#;
    let EventKind::ApprovalRequested { approval } = kind(line) else {
        panic!()
    };
    assert_eq!((approval.tool.as_str(), approval.expires_at), ("bash", 5));
    let line = r#"{"type":"tool.started","sessionId":"s","call":{"id":"c","name":"read","idempotencyKey":"k"}}"#;
    let EventKind::ToolStarted { call } = kind(line) else {
        panic!()
    };
    assert_eq!(call.args, Value::Null);
    let line = r#"{"type":"session.started","sessionId":"s","provider":"p","model":"m","prompt":"x","system":null}"#;
    assert!(matches!(kind(line), EventKind::SessionStarted(started) if started.system.is_none()));
}

#[test]
fn an_event_from_outside_is_checked() {
    let attachment = |id: &str| json!({ "id": id, "mediaType": "image/png", "bytes": 1 });
    let steer = |fields: Value| {
        let mut event = json!({ "type": "steer.applied", "sessionId": "s", "text": "x" });
        event
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        Event::parse(event)
            .map(|_| ())
            .map_err(|issue| issue.to_string())
    };
    let hash = "0".repeat(64);
    assert_eq!(steer(json!({ "attachments": [attachment(&hash)] })), Ok(()));
    let error = steer(json!({ "attachments": [attachment("../../secret")] })).unwrap_err();
    assert_eq!(error, "attachments.0.id: Invalid string");
    let error = steer(json!({ "attachments": vec![attachment(&hash); 6] })).unwrap_err();
    assert_eq!(error, "attachments: Too big: expected at most 5 items");
    let entry =
        json!({ "name": "a", "kind": "image", "size": 1, "mediaIndexes": [1], "blockIndexes": [] });
    let snapshot = json!({ "media": [attachment(&hash)], "blocks": [], "entries": [entry] });
    let error = steer(json!({ "attachmentSnapshot": snapshot })).unwrap_err();
    assert_eq!(
        error,
        "attachmentSnapshot: Invalid saved attachment indexes"
    );
    assert!(steer(json!({ "voiceShare": 101 })).is_err());
    let context =
        json!({ "kind": "task", "source": "s", "label": "l", "text": "x".repeat(60_000) });
    let error = steer(json!({ "contexts": vec![context; 3] })).unwrap_err();
    assert_eq!(
        error,
        "contexts: Attached context exceeds 150000 characters"
    );
    let worker = json!({ "type": "worker.event", "sessionId": "s", "event": { "type": "guard.stuck", "sessionId": "s" } });
    assert!(Event::parse(worker.clone()).is_ok());
    assert!(
        Event::parse(json!({ "type": "worker.event", "sessionId": "s", "event": worker })).is_err()
    );
    let grant = json!({ "owner": "s", "policy": hash, "kind": "exact", "requestKey": "x" });
    let approval = json!({ "type": "approval.resolved", "sessionId": "s", "id": "a", "choice": "deny", "by": "user", "sessionGrant": grant });
    assert!(Event::parse(approval).is_err());
}

#[test]
fn a_journal_line_and_a_result_keep_their_fields() {
    let line = r#"{"seq":3,"ts":"2026-01-01T00:00:00.000Z","schemaVersion":1,"sessionId":"s","event":{"type":"turn.started","sessionId":"s","turn":1}}"#;
    let envelope: EventEnvelope = parse_as(line).unwrap();
    assert_eq!(serde_json::to_string(&envelope).unwrap(), line);
    let line = r#"{"sessionId":"s","pass":false,"stopReason":"error","summary":"","turns":0,"usage":{"input":1,"output":2,"cached":0}}"#;
    let result: RunResult = parse_as(line).unwrap();
    assert_eq!(serde_json::to_string(&result).unwrap(), line);
}

#[test]
fn half_of_a_surrogate_pair_does_not_lose_the_event() {
    let event: Event =
        parse_as(r#"{"type":"message.delta","sessionId":"s","text":"a\ud83d"}"#).unwrap();
    assert_eq!(
        event.kind,
        EventKind::MessageDelta {
            text: "a\u{fffd}".into()
        }
    );
}

#[test]
fn mutated_paths_come_from_the_data_then_from_the_argument() {
    let call = |args: Value| ToolCall {
        id: "c".into(),
        name: "edit".into(),
        args,
        extra_content: None,
    };
    let result = |data: Value| ToolResult {
        data: Some(data),
        ..ToolResult::ok(String::new())
    };
    let data = json!({ "path": " a.ts ", "files": [{ "path": "b.ts" }, "a.ts", ""], "edited": ["c.ts"], "other": "d.ts" });
    assert_eq!(
        tool::mutated_paths(&call(json!({ "path": "z.ts" })), &result(data)),
        ["a.ts", "b.ts", "c.ts"]
    );
    assert_eq!(
        tool::mutated_paths(&call(json!({ "path": "z.ts" })), &result(json!({}))),
        ["z.ts"]
    );
    assert!(tool::mutated_paths(&call(json!("z.ts")), &ToolResult::ok(String::new())).is_empty());
}
