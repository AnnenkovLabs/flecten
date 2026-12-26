use std::fs;
use std::path::Path;

use fl_base::paths::session_paths;
use fl_events::Event;
use serde_json::{Value, json};

pub const TS: &str = "2026-10-25T12:00:00.000Z";

pub fn event(value: Value) -> Event {
    Event::parse(value).unwrap()
}

pub fn started(id: &str, prompt: &str) -> Value {
    json!({ "type": "session.started", "sessionId": id, "provider": "test", "model": "test", "prompt": prompt })
}

pub fn answer(id: &str, text: &str) -> Value {
    json!({ "type": "message.finished", "sessionId": id, "text": text, "reasoning": "", "toolCalls": [] })
}

pub fn turn(id: &str, name: &str, turn: u64) -> Value {
    match name {
        "started" => json!({ "type": "turn.started", "sessionId": id, "turn": turn }),
        _ => json!({ "type": "turn.finished", "sessionId": id, "turn": turn, "reason": "end" }),
    }
}

pub fn finished(id: &str, reason: &str) -> Value {
    json!({
        "type": "session.finished",
        "sessionId": id,
        "result": {
            "sessionId": id,
            "pass": reason == "done",
            "stopReason": reason,
            "summary": "done",
            "turns": 1,
            "usage": { "input": 1, "output": 1, "cached": 0 },
        },
    })
}

pub fn envelope(seq: u64, event: &Value) -> Value {
    let id = event["sessionId"].as_str().unwrap_or("s");
    json!({ "seq": seq, "ts": TS, "schemaVersion": 1, "sessionId": id, "event": event })
}

pub fn lines(events: &[Value]) -> String {
    let numbered = events.iter().zip(1..);
    numbered
        .map(|(event, seq)| format!("{}\n", envelope(seq, event)))
        .collect()
}

/// Writes a file with its folders.
pub fn put(path: &Path, content: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// Writes the journal of a session.
pub fn seed(cwd: &Path, id: &str, events: &[Value]) {
    put(&session_paths(cwd, id).unwrap().events, lines(events));
}

pub fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

pub fn read_json(path: &Path) -> Value {
    serde_json::from_str(&text(path)).unwrap()
}
