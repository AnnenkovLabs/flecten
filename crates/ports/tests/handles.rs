use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fl_base::json::JsonObject;
use fl_events::{Event, EventKind};
use fl_ports::{
    CommandReply, OnDrop, SessionPeek, StampedEvent, ToolFailureKind, refusal, refusal_of,
    refusal_with, tool_failure, tool_failure_kind,
};
use serde_json::json;

#[test]
fn a_handle_ends_once() {
    let ended = Arc::new(AtomicUsize::new(0));
    let handle = |count: &Arc<AtomicUsize>| {
        let count = count.clone();
        OnDrop::new(Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }))
    };
    drop(handle(&ended));
    assert_eq!(ended.load(Ordering::SeqCst), 1);
    handle(&ended).forget();
    drop(OnDrop::none());
    assert_eq!(ended.load(Ordering::SeqCst), 1);
}

#[test]
fn errors_say_what_they_are() {
    let failure = tool_failure(ToolFailureKind::Transient, "Try again.");
    assert_eq!(
        tool_failure_kind(&failure),
        Some(ToolFailureKind::Transient)
    );
    assert_eq!(tool_failure_kind(&refusal("busy", "Wait.")), None);
    let error = refusal_with(
        "conflict",
        "Changed.",
        JsonObject::from_iter([("revision".to_owned(), json!("r2"))]),
    );
    let found = refusal_of(&error).expect("a refusal");
    assert_eq!(
        (found.code.as_str(), &found.fields["revision"]),
        ("conflict", &json!("r2"))
    );
    assert!(refusal_of(&failure).is_none());
}

#[test]
fn replies_and_events_have_the_shape_of_the_wire() {
    assert_eq!(
        CommandReply::Duplicate.into_json().expect("json"),
        json!({ "duplicate": true })
    );
    let event = Event::new("s", EventKind::MessageDelta { text: "a".into() });
    let stamped = StampedEvent {
        event,
        seq: 4,
        timestamp: 9,
        reasoning_started_at: None,
    };
    let value = serde_json::to_value(stamped).expect("json");
    assert_eq!(
        value,
        json!({ "type": "message.delta", "sessionId": "s", "text": "a", "seq": 4, "timestamp": 9 })
    );
}

#[test]
fn what_a_session_does_now_starts_with_its_state() {
    let state = json!({
        "sessionId": "s", "epoch": "e", "revision": 1, "phase": "running", "running": true,
        "interrupted": false, "turns": 1, "queue": [], "approvals": [], "jobs": [],
    });
    let peek = SessionPeek {
        state: Some(serde_json::from_value(state).unwrap()),
        running: true,
        ..SessionPeek::default()
    };
    let text = serde_json::to_string(&peek).unwrap();
    assert!(text.starts_with(r#"{"state":"#), "{text}");
}
