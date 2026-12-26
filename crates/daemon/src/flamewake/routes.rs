//! `/v1/flamewake`: the state of the engine and the desktop tasks that lines give it.

use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::Request;
use axum::response::Response;
use fl_base::{Result, hash};
use fl_daemon_core::{ProblemCode, allow, body, json, not_found, refuse};
use fl_proto_services::flamewake::FlamewakeDaemonAsk;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::engine::Flamewake;
use crate::lines::LinesObserver;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    line_id: String,
    from: String,
    text: String,
}

/// The tasks the engine has not finished.
#[derive(Default)]
pub(super) struct DesktopTasks {
    open: Mutex<IndexMap<String, Task>>,
}

impl DesktopTasks {
    pub fn finish(&self, lines: &LinesObserver, id: &str, ok: bool, text: &str) {
        let task = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shift_remove(id);
        let Some(task) = task else { return };
        let state = if ok { "finished" } else { "failed" };
        lines.send(json!({
            "lineId": task.line_id,
            "kind": "task",
            "source": "Flamewake",
            "state": state,
            "reason": state,
            "body": text,
            "trust": "relay",
            "dedupeKey": id,
            "gate": false,
        }));
    }

    pub fn fail_all(&self, lines: &LinesObserver, why: &str) {
        let ids: Vec<String> = {
            let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            open.keys().cloned().collect()
        };
        for id in ids {
            self.finish(lines, &id, false, why);
        }
    }
}

/// Answers `/v1/flamewake[/tasks[/id]]`; `parts` is the path from `v1` on.
pub(crate) async fn route(
    engine: Arc<Flamewake>,
    request: Request,
    parts: Vec<String>,
) -> Result<Response> {
    let resource = parts.get(2).map(String::as_str);
    let id = parts.get(3);
    let tasks = &engine.tasks;
    let open = || tasks.open.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(resource) = resource else {
        allow(&request, &["GET"])?;
        let listed: Vec<Value> = open()
            .iter()
            .map(|(id, task)| {
                let mut row = json!(task);
                row["id"] = id.as_str().into();
                row
            })
            .collect();
        let inner = engine.lock();
        let mut reply = json!(inner.status);
        if let Some(state) = inner.history.state() {
            reply["state"] = json!(state);
        }
        reply["tasks"] = listed.into();
        return Ok(json(200, &reply));
    };
    if resource != "tasks" {
        return Err(not_found());
    }
    if let Some(id) = id {
        allow(&request, &["DELETE"])?;
        if !open().contains_key(id) {
            return Err(not_found());
        }
        engine.send(&FlamewakeDaemonAsk::Drop { id: id.clone() })?;
        return Ok(json(200, &json!({})));
    }
    allow(&request, &["POST"])?;
    let task = fl_base::json::from_value::<Task>(body(request).await?)
        .ok()
        .filter(|task| !task.text.is_empty());
    let Some(task) = task else {
        let message = "Invalid desktop task.";
        return Err(refuse(422, ProblemCode::InvalidCommand, message));
    };
    let id = hash::uuid();
    engine.send(&FlamewakeDaemonAsk::Task {
        id: id.clone(),
        from: task.from.clone(),
        text: task.text.clone(),
    })?;
    open().insert(id.clone(), task);
    Ok(json(200, &json!({ "id": id })))
}
