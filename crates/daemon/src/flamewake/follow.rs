//! What the messages of a passed chat mean, and the commands that start it.

use fl_base::json::JsonObject;
use fl_base::utf16;
use fl_ports::CommandInput;
use serde_json::Value;

use super::pass::{NEWS, Run};

/// What one message of a passed chat tells, and whether the chat is over.
pub(super) fn follow(run: &mut Run, raw: &JsonObject) -> (Vec<String>, bool) {
    let kind = |value: &JsonObject| value.get("type").and_then(Value::as_str).map(str::to_owned);
    let worker = kind(raw).as_deref() == Some("worker.event");
    let mut event = match raw.get("event").and_then(Value::as_object) {
        Some(event) if worker => event,
        _ => raw,
    };
    match kind(event).as_deref() {
        Some("session.started") if worker => run.worker = true,
        Some("session.finished") if worker => run.worker = false,
        _ => {}
    }
    if kind(event).as_deref() == Some("subagent.event")
        && let Some(nested) = event.get("event").and_then(Value::as_object)
    {
        event = nested;
    }
    let mut news = Vec::new();
    let mut over = false;
    if matches!(
        kind(event).as_deref(),
        Some("approval.requested" | "question.requested")
    ) {
        let request = event.get("approval").or_else(|| event.get("question"));
        if let Some(id) = request.and_then(|request| request["id"].as_str())
            && run.requests.insert(id.to_owned())
        {
            news.push("It waits for the user's answer in Flecten.".to_owned());
        }
    }
    let text = |key: &str| raw.get(key).and_then(Value::as_str);
    let top = kind(raw).unwrap_or_default();
    let private = raw.get("private").and_then(Value::as_bool) == Some(true);
    if top == "message.finished"
        && !private
        && let Some(said) = text("text")
    {
        run.message = utf16::head(said, NEWS).to_owned();
    }
    if top == "error" && text("code") == Some("run_failed") {
        news.push(text("message").unwrap_or_default().to_owned());
        over = true;
    }
    if top == "session.finished" && !run.worker {
        let result = raw.get("result");
        let field = |key: &str| result.and_then(|result| result.get(key)?.as_str());
        if let (Some(reason), Some(summary)) = (field("stopReason"), field("summary")) {
            let success = matches!(reason, "done" | "end") && !run.message.is_empty();
            let told = match (success, summary) {
                (true, _) => run.message.as_str(),
                (false, "") => reason,
                (false, summary) => summary,
            };
            news.push(utf16::head(told, NEWS).to_owned());
            over = true;
        }
    }
    (news, over)
}

pub(super) fn command(kind: &str, fields: Value) -> CommandInput {
    let fields = match fields {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    };
    CommandInput::new(kind, fields)
}

pub(super) fn accepted(line: &str) -> Option<bool> {
    serde_json::from_str::<Value>(line).ok()?["ok"].as_bool()
}
