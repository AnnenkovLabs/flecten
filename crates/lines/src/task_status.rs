//! What a runtime says about the session of a task.

use std::collections::BTreeSet;

use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use fl_proto::question::PendingQuestion;
use serde::Deserialize;
use serde_json::Value;

use crate::requests::{Approval, Pending};

const WRITERS: [&str; 4] = ["write", "edit", "apply_patch", "notebook_edit"];

/// The answer to `status` for one session.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Status {
    info: Option<Info>,
    pub state: TaskState,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    access_mode: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskState {
    pub running: bool,
    pub phase: Option<String>,
    pub session_state: Option<Waits>,
    pub worker: Option<WorkerState>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WorkerState {
    pub running: bool,
    pub state: Option<Waits>,
    pub watchdog: Vec<Watchdog>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Watchdog {
    pub kind: String,
    pub incident_id: String,
}

/// The part of a session state that Lines reads.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Waits {
    pub phase: String,
    pub approvals: Vec<Approval>,
    pub questions: Option<Vec<PendingQuestion>>,
}

impl Status {
    pub fn parse(reply: JsonObject) -> Result<Self> {
        fl_base::json::from_value(Value::Object(reply))
            .map_err(|error| Error::invalid(format!("Unexpected task status: {error}")))
    }

    /// The access mode of the computer that runs the task.
    pub fn access_mode(&self) -> Option<&str> {
        self.info.as_ref().map(|info| info.access_mode.as_str())
    }

    /// The states of the chat and of its Worker.
    pub fn waits(&self) -> impl Iterator<Item = &Waits> {
        let worker = self
            .state
            .worker
            .as_ref()
            .and_then(|worker| worker.state.as_ref());
        self.state.session_state.iter().chain(worker)
    }
}

/// The approvals and questions a task really waits on.
pub(crate) fn pending_of(status: &Status) -> Vec<Pending> {
    let approvals = status
        .waits()
        .flat_map(|waits| waits.approvals.iter().cloned())
        .map(|approval| Pending::Approval { approval });
    let questions = status
        .waits()
        .flat_map(|waits| waits.questions.iter().flatten().cloned())
        .map(|question| Pending::Question { question });
    approvals.chain(questions).collect()
}

fn changed_paths(event: &Value) -> Vec<&str> {
    let event = event.get("event").unwrap_or(event);
    let writes = event["type"] == "tool.finished"
        && event["result"]["ok"] == true
        && event["call"]["name"]
            .as_str()
            .is_some_and(|name| WRITERS.contains(&name));
    if !writes {
        return Vec::new();
    }
    let data = &event["result"]["data"];
    let files = data["files"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|file| &file["path"]);
    std::iter::once(&data["path"])
        .chain(files)
        .filter_map(Value::as_str)
        .filter(|path| !path.is_empty())
        .collect()
}

/// How many files the calls of a journal changed.
pub(crate) fn changed_files(events: &[Value]) -> usize {
    let paths: BTreeSet<_> = events.iter().flat_map(changed_paths).collect();
    paths.len()
}

/// The last message of the agent that the person may see.
pub(crate) fn last_message(events: &[Value]) -> &str {
    events
        .iter()
        .rev()
        .find(|event| event["type"] == "message.finished" && event["private"] != true)
        .and_then(|event| event["text"].as_str())
        .unwrap_or_default()
}
