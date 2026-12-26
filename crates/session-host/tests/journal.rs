use std::sync::Arc;

use fl_events::{Event, EventKind};
use fl_ports::StampedEvent;
use fl_session_host::EventJournal;
use serde_json::json;

use crate::support::{answered, delta, ended, event, finished, of_worker, started, started_with};

fn journal(secrets: &[&str]) -> EventJournal {
    let secrets: Vec<String> = secrets.iter().map(|&secret| secret.to_owned()).collect();
    EventJournal::new(Arc::new(move || secrets.clone()))
}

fn names(events: &[StampedEvent]) -> Vec<&str> {
    events.iter().map(|stamped| stamped.event.name()).collect()
}

fn text(events: &[StampedEvent]) -> String {
    let texts = events
        .iter()
        .filter_map(|stamped| match &stamped.event.kind {
            EventKind::MessageDelta { text } => Some(text.as_str()),
            _ => None,
        });
    texts.collect()
}

#[test]
fn a_second_window_replays_the_run_in_progress() {
    let mut journal = journal(&[]);
    let mut live = journal.accept(started("s_1", "go"));
    live.extend(journal.accept(delta("s_1", "Hel")));
    live.extend(journal.accept(delta("s_1", "lo ")));
    let replay = journal.replay("s_1");
    assert!(replay.running);
    assert_eq!(names(&replay.events)[0], "session.started");
    assert_eq!(text(&replay.events), text(&live));
    let last = live.last().unwrap().seq;
    assert_eq!(
        (replay.seq, replay.events.last().unwrap().seq),
        (last, last)
    );
    assert!(
        live.iter()
            .zip(1..)
            .all(|(stamped, seq)| stamped.seq == seq)
    );

    live.extend(journal.accept(answered("s_1", "Hello")));
    live.extend(journal.accept(finished("s_1")));
    let replay = journal.replay("s_1");
    assert!(!replay.running);
    assert_eq!(
        names(&replay.events),
        ["session.started", "message.finished", "session.finished"]
    );
    let times = |events: &[StampedEvent]| {
        let first = events
            .iter()
            .find(|stamped| stamped.event.name() == "session.started");
        (first.unwrap().timestamp, events.last().unwrap().timestamp)
    };
    assert_eq!(times(&replay.events), times(&live));

    journal.accept(started("s_1", "again"));
    assert_eq!(journal.replay("s_1").events.len(), 1);
    let other = journal.replay("s_other");
    assert!(other.events.is_empty() && !other.running);
}

#[test]
fn keys_in_pieces_are_masked_and_no_word_is_lost() {
    let mut journal = journal(&["opaque credential"]);
    let mut live = journal.accept(started("s", "go"));
    for part in ["Hello sk-ab", "cdefghijklmno", "pqrstuvwxyz. Done"] {
        live.extend(journal.accept(delta("s", part)));
    }
    live.extend(journal.accept(answered("s", "Hello sk-abcdefghijklmnopqrstuvwxyz. Done")));
    assert_eq!(text(&live), "Hello [redacted:sk-a…wxyz]. Done");
    let told = serde_json::to_string(&(&live, journal.replay("s"))).unwrap();
    assert!(!told.contains("sk-abcdefghijklmnopqrstuvwxyz"));
    assert!(
        live.iter()
            .zip(1..)
            .all(|(stamped, seq)| stamped.seq == seq)
    );

    let reasoning =
        |text: &str| event(json!({ "type": "reasoning.delta", "sessionId": "s", "text": text }));
    let call = |delta: &str| {
        event(json!({ "type": "tool_call.progress", "sessionId": "s", "index": 0, "delta": delta }))
    };
    let mut live = Vec::new();
    for part in [
        reasoning("why opaque "),
        call("tool opa"),
        reasoning("credential done"),
        call("que credential done"),
        ended("s", "end"),
    ] {
        live.extend(journal.accept(part));
    }
    let (mut thoughts, mut arguments) = (String::new(), String::new());
    for stamped in &live {
        match &stamped.event.kind {
            EventKind::ReasoningDelta { text, .. } => thoughts.push_str(text),
            EventKind::ToolCallProgress { delta, .. } => {
                arguments.push_str(delta.as_deref().unwrap_or_default())
            }
            _ => {}
        }
    }
    assert_eq!(thoughts, "why [redacted] done");
    assert_eq!(arguments, "tool [redacted] done");
}

#[test]
fn the_end_of_the_conversation_does_not_cut_a_word_of_the_worker() {
    let mut journal = journal(&["opaque credential"]);
    journal.accept(started("s", "go"));
    let mut live = journal.accept(of_worker("s", &delta("s_worker", "say opaque cred")));
    live.extend(journal.accept(finished("s")));
    live.extend(journal.accept(of_worker("s", &delta("s_worker", "ential now"))));
    live.extend(journal.accept(of_worker("s", &answered("s_worker", "say it"))));
    let told = serde_json::to_string(&live).unwrap();
    assert!(
        told.contains("[redacted]") && !told.contains("cred"),
        "{told}"
    );
}

#[test]
fn a_long_thought_is_kept_short_without_losing_when_it_began() {
    let mut journal = journal(&[]);
    let thought = || event(json!({ "type": "reasoning.delta", "sessionId": "s", "text": "b " }));
    journal.accept(started("s", "go"));
    journal.accept(event(
        json!({ "type": "turn.started", "sessionId": "s", "turn": 1 }),
    ));
    let mut first = None;
    for _ in 0..20_010 {
        let live = journal.accept(thought());
        first = first.or(live.first().map(|stamped| stamped.timestamp));
    }
    let replay = journal.replay("s");
    assert!(names(&replay.events).contains(&"turn.started"));
    let thoughts: Vec<_> = replay
        .events
        .iter()
        .filter(|stamped| stamped.event.name() == "reasoning.delta")
        .collect();
    assert!((1..100).contains(&thoughts.len()), "{}", thoughts.len());
    assert_eq!(Some(thoughts[0].timestamp), first);
    let done = journal.accept(answered("s", "ok"));
    assert_eq!(done.last().unwrap().reasoning_started_at, first);
}

#[test]
fn a_replay_runs_until_the_worker_ends_too() {
    let mut journal = journal(&[]);
    for event in [
        started("s", "go"),
        of_worker("s", &started("s_worker", "work")),
        finished("s"),
    ] {
        journal.accept(event);
    }
    assert!(journal.replay("s").running);
    let stopped =
        json!({ "type": "run.interrupted", "sessionId": "s_worker", "at": 1, "reason": "stopped" });
    journal.accept(of_worker("s", &event(stopped)));
    assert!(!journal.replay("s").running);
}

#[test]
fn agents_that_write_at_the_same_time_do_not_mix() {
    let mut journal = journal(&["secret-123456"]);
    journal.accept(started("s", "go"));
    let of_agent = |id: &str, inner: Event| {
        let agent =
            json!({ "type": "subagent.event", "sessionId": "s_worker", "id": id, "event": inner });
        of_worker("s", &event(agent))
    };
    let mut live = Vec::new();
    for part in [
        of_agent("one", delta("one", "secret-")),
        of_agent("two", delta("two", "sibling progress ")),
        of_agent("one", delta("one", "123456")),
        of_agent("one", answered("one", "secret-123456")),
    ] {
        live.extend(journal.accept(part));
    }
    let (told, replay) = (
        json!(live).to_string(),
        json!(journal.replay("s")).to_string(),
    );
    assert!(
        !told.contains("secret-") && !replay.contains("secret-"),
        "{told}"
    );
    assert!(replay.contains("sibling progress"), "{replay}");
}

#[test]
fn a_new_run_of_the_same_task_keeps_its_progress_once() {
    let mut journal = journal(&[]);
    let progress = json!({
        "taskId": "reading", "revision": 1, "status": "running", "phase": "working",
        "basis": "activity", "rounds": 1, "check": "absent", "reviewed": false, "at": 1_000,
        "startedAt": 1_000, "activeMs": 0, "value": 0.1, "confirmed": 0,
        "drift": { "ceiling": 0.2, "tauMs": 1_000 },
    });
    let progress =
        event(json!({ "type": "task.progress", "sessionId": "s", "progress": progress }));
    let wake = started_with(
        "s",
        json!({ "prompt": "", "role": "talker", "internal": true }),
    );
    let mut live = journal.accept(started_with("s", json!({ "role": "talker" })));
    for event in [progress, wake, answered("s", "Comparison prepared")] {
        live.extend(journal.accept(event));
    }
    assert_eq!(json!(journal.replay("s").events), json!(live[1..]));
}
