//! Which chats of one folder wait for the person. It keeps opaque ids only: no tool targets,
//! question text or other session content.

use std::collections::{BTreeMap, BTreeSet};

use fl_base::json::JsonObject;
use serde_json::Value;

#[derive(Default)]
struct Role {
    approvals: BTreeSet<String>,
    /// Question ids, with whether the question outlives its run.
    questions: BTreeMap<String, bool>,
    retired: BTreeSet<String>,
    epoch: String,
    revision: f64,
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

impl Role {
    fn snapshot(&mut self, state: &Value) {
        let (Some(approvals), questions) = (state["approvals"].as_array(), &state["questions"])
        else {
            return;
        };
        let questions = match questions {
            Value::Null => &[][..],
            Value::Array(questions) => questions,
            _ => return,
        };
        let epoch = text(state, "epoch").unwrap_or_default();
        let revision = state["revision"].as_f64().unwrap_or(0.0);
        if self.retired.contains(epoch) || (epoch == self.epoch && revision <= self.revision) {
            return;
        }
        if !self.epoch.is_empty() && self.epoch != epoch {
            self.retired.insert(std::mem::take(&mut self.epoch));
        }
        self.epoch = epoch.to_owned();
        self.revision = revision;
        self.approvals = approvals
            .iter()
            .filter_map(|approval| text(approval, "id").map(str::to_owned))
            .collect();
        self.questions = questions
            .iter()
            .filter_map(|question| {
                let id = text(question, "id")?.to_owned();
                Some((id, question["background"] == true))
            })
            .collect();
    }

    fn apply(&mut self, kind: &str, event: &Value) {
        match kind {
            "session.state" => self.snapshot(&event["state"]),
            "approval.requested" => {
                if let Some(id) = text(&event["approval"], "id") {
                    self.approvals.insert(id.to_owned());
                }
            }
            "approval.resolved" => {
                if let Some(id) = text(event, "id") {
                    self.approvals.remove(id);
                }
            }
            "question.requested" => {
                if let Some(id) = text(&event["question"], "id") {
                    let background = event["question"]["background"] == true;
                    self.questions.insert(id.to_owned(), background);
                }
            }
            "question.resolved" => {
                if let Some(id) = text(&event["resolution"], "id") {
                    self.questions.remove(id);
                }
            }
            "session.finished" | "run.interrupted" => {
                self.approvals.clear();
                // A non-blocking ask can outlive a completed run.
                let done = matches!(text(&event["result"], "stopReason"), Some("done" | "end"));
                self.questions.retain(|_, background| done && *background);
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct Session {
    main: Role,
    worker: Role,
}

impl Session {
    fn counts(&self) -> (u64, u64) {
        let approvals = self.main.approvals.len() + self.worker.approvals.len();
        let questions = self.main.questions.len() + self.worker.questions.len();
        (approvals as u64, questions as u64)
    }
}

/// The waits of one folder. The outer session id owns both roles.
#[derive(Default)]
pub struct WorkspaceWaits(BTreeMap<String, Session>);

const EVENTS: [&str; 7] = [
    "session.state",
    "approval.requested",
    "approval.resolved",
    "question.requested",
    "question.resolved",
    "session.finished",
    "run.interrupted",
];

impl WorkspaceWaits {
    fn update(&mut self, id: &str, worker: bool, event: &Value) -> bool {
        let Some(kind) = text(event, "type").filter(|kind| EVENTS.contains(kind)) else {
            return false;
        };
        if id.is_empty() {
            return false;
        }
        let mut session = self.0.remove(id).unwrap_or_default();
        let before = session.counts();
        let role = if worker {
            &mut session.worker
        } else {
            &mut session.main
        };
        role.apply(kind, event);
        let after = session.counts();
        // Keep revision cursors after resolution, so older status reads cannot restore a badge.
        if after != (0, 0) || !session.main.epoch.is_empty() || !session.worker.epoch.is_empty() {
            self.0.insert(id.to_owned(), session);
        }
        before != after
    }

    /// Takes a message of the runtime; true when the number of waits changed.
    pub fn apply(&mut self, message: &JsonObject) -> bool {
        let kind = message.get("type").and_then(Value::as_str);
        if kind == Some("status")
            && let Some(sessions) = message.get("sessions").and_then(Value::as_array)
        {
            let mut changed = false;
            let mut live = BTreeSet::new();
            for entry in sessions {
                let Some(id) = text(entry, "sessionId") else {
                    continue;
                };
                live.insert(id);
                if entry["state"].is_object() {
                    let event =
                        serde_json::json!({ "type": "session.state", "state": entry["state"] });
                    changed |= self.update(id, false, &event);
                }
            }
            self.0.retain(|id, session| {
                let keep = live.contains(id.as_str());
                changed |= !keep && session.counts() != (0, 0);
                keep
            });
            return changed;
        }
        let Some(id) = message.get("sessionId").and_then(Value::as_str) else {
            return false;
        };
        let worker = kind == Some("worker.event");
        let event = if worker {
            message.get("event").cloned().unwrap_or_default()
        } else {
            Value::Object(message.clone())
        };
        self.update(id, worker, &event)
    }

    /// `(session id, approvals, questions)` of every chat that waits.
    pub fn snapshot(&self) -> Vec<(String, u64, u64)> {
        self.0
            .iter()
            .filter_map(|(id, session)| {
                let (approvals, questions) = session.counts();
                (approvals + questions > 0).then(|| (id.clone(), approvals, questions))
            })
            .collect()
    }
}
