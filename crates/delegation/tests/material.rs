use fl_delegation::fresh_look::{WorkTrace, review_material};
use fl_events::{Message, UserMessage};
use serde_json::json;

use crate::support::{asked, tool};

#[test]
fn the_reviewer_sees_only_what_the_person_asked_and_the_last_commands() {
    let mut trace = WorkTrace::default();
    for index in 0..9 {
        let args = json!({"command": format!("run {index}")});
        trace.observe(&tool("bash", args, &format!("output {index}")));
    }
    let notice = Message::User(Box::new(UserMessage {
        content: "A notice".into(),
        synthetic: true,
        sent_at: Some(2),
        ..UserMessage::default()
    }));
    let messages = [
        asked("First"),
        notice,
        Message::user("A hook".into()),
        asked("Second"),
    ];
    let material = review_material(&messages, "Report", &trace, &[]);
    assert!(material.contains("First\n\n---\n\nSecond"));
    assert!(!material.contains("A notice") && !material.contains("A hook"));
    assert!(!material.contains("output 0") && material.contains("output 8"));
    assert!(!material.contains("Files the author changed"));
}
