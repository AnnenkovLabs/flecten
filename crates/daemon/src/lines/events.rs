//! What each message of a workspace means for the task of a chat.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use fl_base::json::JsonObject;
use fl_base::{time, utf16};
use fl_ports::OnDrop;
use fl_proto::actor::{Actor, is_human};
use serde_json::{Value, json};

use super::Observed;
use super::report::Task;
pub(super) use super::session::Seen;
use super::session::{Session, inner, last_lines, shown, text};

const FINAL_TEXT: usize = 1500;

#[derive(Default)]
pub(super) struct Outcome {
    pub events: Vec<Value>,
    pub released: Vec<OnDrop>,
}

/// Takes in one message of a workspace that is not the home.
pub(super) fn observe(
    seen: &mut Seen,
    owners: &HashSet<String>,
    workspace: &Observed,
    raw: &JsonObject,
    now: Instant,
) -> Outcome {
    let mut out = Outcome::default();
    let kind = text(raw, "type").unwrap_or_default();
    if kind == "agent.exit" {
        // The chats of a runtime that died are over; the next one reports them again.
        if let Some((_, sessions)) = seen.get_mut(workspace.id()) {
            for (id, session) in sessions.iter_mut() {
                session.running = false;
                session.worker = false;
                let task = Task {
                    workspace,
                    id,
                    owned: session.task || owners.contains(&format!("{}/{id}", workspace.cwd())),
                };
                // Nobody can answer what that runtime asked: the line takes it off the inbox.
                for key in session.pending.drain() {
                    let fields = json!({ "resolved": key });
                    out.events.extend(task.event(None, "", &key, fields));
                }
                session.watchdog.clear();
                out.released.extend(session.lease.take());
            }
        }
        return out;
    }
    let id = match kind {
        "runtime.exhausted" => "workspace",
        _ => match text(raw, "sessionId") {
            Some(id) => id,
            None => return out,
        },
    };
    let entry = seen
        .entry(workspace.id().to_owned())
        .or_insert_with(|| (workspace.clone(), HashMap::new()));
    entry.0 = workspace.clone();
    let sessions = &mut entry.1;
    let session = sessions
        .entry(id.to_owned())
        .or_insert_with(|| Session::new(now));
    session.last = now;
    let worker = kind == "worker.event";
    let mut event = match inner(raw, "event") {
        Some(event) if worker => event,
        _ => raw,
    };
    let child = text(event, "type") == Some("subagent.event");
    if child && let Some(nested) = inner(event, "event") {
        event = nested;
    }
    let owner = format!("{}/{id}", workspace.cwd());
    macro_rules! task {
        () => {
            Task {
                workspace,
                id,
                owned: session.task || owners.contains(&owner),
            }
        };
    }
    let stamp = || match raw.get("timestamp") {
        Some(value) if !value.is_null() => shown(Some(value)),
        _ => time::now_ms().to_string(),
    };
    match text(event, "type").unwrap_or_default() {
        "run" => {
            session.task = true;
            if session.lease.is_none() {
                session.lease = Some(workspace.retain_task());
            }
        }
        "runtime.exhausted" => {
            let detail = "Restart attempts exhausted.";
            out.events
                .extend(session.incident(workspace, id, "runtime stopped", detail, now));
            sessions.retain(|key, active| {
                if key == id {
                    return true;
                }
                out.released.extend(active.lease.take());
                false
            });
        }
        "session.state" => {
            let running = inner(event, "state").and_then(|s| s.get("running")?.as_bool());
            if let Some(running) = running.filter(|_| !child) {
                match worker {
                    true => session.worker = running,
                    false => session.running = running,
                }
            }
            if let Some(alerts) = event.get("watchdog").and_then(Value::as_array) {
                session.watch(alerts, now);
            }
        }
        "session.started" | "steer.applied" if !child => {
            if worker {
                session.worker = true;
                return out;
            }
            let origin = event.get("origin");
            if origin.and_then(Value::as_str) == Some("lines") {
                session.task = true;
            } else {
                let automatic = ["internal", "resumed", "continuation"]
                    .iter()
                    .any(|key| event.get(*key).and_then(Value::as_bool) == Some(true));
                let actor = event
                    .get("actor")
                    .and_then(|actor| fl_base::json::from_value::<Actor>(actor.clone()).ok());
                if !automatic && is_human(actor) {
                    let device = origin
                        .and_then(|origin| origin["device"].as_str())
                        .unwrap_or("desktop");
                    out.events.push(json!({
                        "kind": "activity", "device": device, "written": true,
                    }));
                }
            }
            session.running = true;
            session.last_text.clear();
        }
        "approval.requested" => out.events.extend(task!().approval(session, event)),
        "tool.explained" => out.events.extend(task!().explained(session, event)),
        "question.requested" => out.events.extend(task!().question(session, event)),
        "approval.resolved" | "question.resolved" => {
            let key = match inner(event, "resolution") {
                Some(resolution) => shown(resolution.get("id")),
                None => shown(event.get("id")),
            };
            session.pending.remove(&key);
            let state = session.pending.is_empty().then_some("running");
            let fields = json!({ "resolved": key });
            out.events.extend(task!().event(state, "", &key, fields));
        }
        "task.progress" => {
            // Threads of GitHub show the progress of the tasks a line delegated for them.
            if !child && (session.task || owners.contains(&owner)) {
                out.events.push(json!({
                    "kind": "task.progress",
                    "project": workspace.cwd(),
                    "sessionId": id,
                    "progress": event.get("progress"),
                }));
            }
        }
        "tool.output" => {
            if let Some(chunk) = text(event, "text") {
                session.output = last_lines(&format!("{}{chunk}", session.output));
            }
        }
        "tool.finished" => {
            let (Some(call), Some(result)) = (inner(event, "call"), inner(event, "result")) else {
                return out;
            };
            session.tool_finished(call, result, worker);
        }
        "message.finished" => {
            let private = event.get("private").and_then(Value::as_bool) == Some(true);
            if let Some(said) = text(event, "text").filter(|_| !child && !worker && !private) {
                session.last_text = utf16::head(said, FINAL_TEXT).to_owned();
            }
        }
        "error" => {
            let message = shown(event.get("message"));
            let code = text(event, "code").unwrap_or_default();
            if matches!(code, "provider_failed" | "provider_limit") {
                out.events
                    .extend(session.incident(workspace, id, "provider", &message, now));
            }
            if code == "run_failed" {
                session.running = false;
                session.worker = false;
                out.released.extend(session.lease.take());
                out.events
                    .extend(task!().event(Some("failed"), &message, &stamp(), json!({})));
            }
        }
        "session.finished" if !child => {
            if worker {
                session.worker = false;
                session.watchdog.clear();
                return out;
            }
            session.running = false;
            if session.worker {
                return out;
            }
            let result = inner(event, "result");
            let (Some(reason), Some(summary)) = (
                result.and_then(|r| text(r, "stopReason")),
                result.and_then(|r| text(r, "summary")),
            ) else {
                return out;
            };
            let state = match reason {
                "end" | "done" => "finished",
                "stopped" => "stopped",
                _ => "failed",
            };
            let body = match session.last_text.as_str() {
                "" => utf16::head(summary, FINAL_TEXT),
                said => said,
            }
            .to_owned();
            out.released.extend(session.lease.take());
            out.events
                .extend(task!().event(Some(state), &body, &stamp(), json!({})));
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests;
