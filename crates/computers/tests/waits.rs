use fl_computers::WorkspaceWaits;
use serde_json::{Value, json};

fn apply(waits: &mut WorkspaceWaits, message: Value) -> bool {
    waits.apply(message.as_object().unwrap())
}

#[test]
fn background_questions_outlive_only_a_completed_run() {
    let mut waits = WorkspaceWaits::default();
    let ask = |id: &str, background: bool| {
        json!({ "type": "question.requested", "sessionId": "s",
                "question": { "id": id, "background": background } })
    };
    assert!(apply(&mut waits, ask("q1", true)));
    assert!(apply(&mut waits, ask("q2", false)));
    let done = json!({ "type": "session.finished", "sessionId": "s",
                       "result": { "stopReason": "done" } });
    assert!(apply(&mut waits, done));
    assert_eq!(waits.snapshot(), [("s".to_owned(), 0, 1)]);
    let gone = json!({ "type": "status", "sessions": [] });
    assert!(apply(&mut waits, gone));
    assert!(waits.snapshot().is_empty());
}

#[test]
fn an_older_state_does_not_bring_a_badge_back() {
    let mut waits = WorkspaceWaits::default();
    let state = |revision: u64, approvals: Value| {
        json!({ "type": "session.state", "sessionId": "s",
                "state": { "epoch": "e", "revision": revision, "approvals": approvals } })
    };
    assert!(apply(&mut waits, state(2, json!([{ "id": "a" }]))));
    assert!(apply(&mut waits, state(3, json!([]))));
    assert!(!apply(&mut waits, state(2, json!([{ "id": "a" }]))));
}
