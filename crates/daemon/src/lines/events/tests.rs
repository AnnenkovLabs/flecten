use std::collections::HashSet;
use std::time::Instant;

use serde_json::{Value, json};

use super::super::Observed;
use super::super::session::{QUIET, overdue};
use super::{Outcome, Seen, observe};

fn project() -> Observed {
    Observed::Linked {
        id: "p".into(),
        cwd: "/p".into(),
    }
}

fn feed(seen: &mut Seen, message: Value) -> Outcome {
    let Value::Object(message) = message else {
        panic!("not an object");
    };
    observe(seen, &HashSet::new(), &project(), &message, Instant::now())
}

fn approval(id: &str, call: &str) -> Value {
    json!({ "type": "approval.requested", "sessionId": "s1", "approval": {
        "id": id, "callId": call, "tool": "bash", "target": "bun install",
        "reason": "ask", "action": "shell",
    } })
}

fn explained(call: &str) -> Value {
    json!({ "type": "tool.explained", "sessionId": "s1", "callId": call,
        "explanation": "Installs the packages" })
}

fn start(seen: &mut Seen) {
    let started = json!({ "type": "session.started", "sessionId": "s1", "origin": "lines" });
    feed(seen, started);
}

#[test]
fn a_waiting_command_carries_its_explanation_whichever_comes_first() {
    let mut seen = Seen::new();
    start(&mut seen);
    assert!(feed(&mut seen, explained("early")).events.is_empty());
    let asked = feed(&mut seen, approval("a1", "early")).events;
    let pending = &asked[0]["pending"]["approval"];
    assert_eq!(pending["explanation"], "Installs the packages");
    assert_eq!(asked[0]["state"], "waiting_approval");

    feed(&mut seen, approval("a2", "late"));
    let told = feed(&mut seen, explained("late")).events;
    assert_eq!(told[0]["explained"]["callId"], "late");
}

#[test]
fn a_runtime_that_died_frees_its_tasks_and_is_not_silent() {
    let mut seen = Seen::new();
    start(&mut seen);
    feed(&mut seen, json!({ "type": "run", "sessionId": "s1" }));
    feed(&mut seen, approval("a1", "c1"));
    let out = feed(&mut seen, json!({ "type": "agent.exit", "code": 1 }));
    assert_eq!(out.released.len(), 1);
    assert_eq!(out.events[0]["resolved"], "a1");
    assert!(overdue(&mut seen, Instant::now() + QUIET * 2).is_empty());
}

#[test]
fn a_finished_task_reports_its_last_words_and_a_silent_one_is_an_incident() {
    let mut seen = Seen::new();
    start(&mut seen);
    let late = Instant::now() + QUIET * 2;
    let silent = overdue(&mut seen, late);
    assert_eq!(silent[0]["kind"], "incident");
    assert!(overdue(&mut seen, late).is_empty());

    let said = json!({ "type": "message.finished", "sessionId": "s1", "text": "Done it." });
    feed(&mut seen, said);
    let over = json!({ "type": "session.finished", "sessionId": "s1",
        "result": { "stopReason": "done", "summary": "Fixed" } });
    let events = feed(&mut seen, over).events;
    assert_eq!(events[0]["state"], "finished");
    assert_eq!(events[0]["body"], "Done it.");
}
