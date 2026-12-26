//! The Agent Client Protocol: JSON-RPC 2.0 lines on the standard streams.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use fl_app::AppService;
use fl_base::{Result, hash};
use fl_events::command::{RunCommand, StopMode};
use fl_events::{Command, Event, RoutedCommand};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::task::JoinSet;

use super::out;

fn write(payload: Value) {
    let mut message = json!({ "jsonrpc": "2.0" });
    if let (Value::Object(message), Value::Object(payload)) = (&mut message, payload) {
        message.extend(payload);
    }
    out(&format!("{}\n", fl_base::json::stringify(&message)));
}

pub(super) fn prompt_text(params: &Value) -> String {
    match &params["prompt"] {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| block["type"] == "text")
            .filter_map(|block| block["text"].as_str())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// What an event tells the client of a session.
pub(super) fn update(event: &Value) -> Option<Value> {
    let update = match event["type"].as_str()? {
        "message.delta" => json!({
            "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": event["text"] },
        }),
        "tool.started" => json!({
            "sessionUpdate": "tool_call",
            "toolCallId": event["call"]["id"],
            "title": event["call"]["name"],
            "status": "in_progress",
        }),
        "tool.finished" => json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": event["call"]["id"],
            "status": match event["result"]["ok"].as_bool() {
                Some(true) => "completed",
                _ => "failed",
            },
        }),
        _ => return None,
    };
    Some(json!({
        "method": "session/update",
        "params": { "sessionId": event["sessionId"], "update": update },
    }))
}

/// Serves initialize, `session/new`, `session/prompt` and `session/cancel` until stdin ends.
pub(super) async fn bridge(app: &Arc<AppService>, cwd: &Path) -> Result<()> {
    let active: Arc<Mutex<HashSet<String>>> = Arc::default();
    let listed = Arc::clone(&active);
    let subscription = app.sessions().subscribe(Arc::new(move |event: &Event| {
        let known = listed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&event.session_id);
        if known
            && let Ok(event) = serde_json::to_value(event)
            && let Some(update) = update(&event)
        {
            write(update);
        }
    }));
    let remember = |id: &str| {
        active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_owned());
    };
    let new_session = || format!("s_{}", hash::uuid());
    let mut runs = JoinSet::new();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let outcome: Result<()> = async {
        while let Some(line) = lines.next_line().await? {
            let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            let Some(method) = message["method"].as_str() else {
                continue;
            };
            let id = message.get("id").cloned();
            let params = &message["params"];
            let reply = |key: &str, value: Value| {
                if let Some(id) = &id {
                    let mut payload = json!({ "id": id });
                    payload[key] = value;
                    write(payload);
                }
            };
            match method {
                "initialize" => reply(
                    "result",
                    json!({
                        "protocolVersion": 1,
                        "agentCapabilities": { "loadSession": true },
                        "agentInfo": { "name": "flecten", "version": env!("CARGO_PKG_VERSION") },
                    }),
                ),
                "session/new" => {
                    let session = new_session();
                    remember(&session);
                    reply("result", json!({ "sessionId": session, "cwd": cwd }));
                }
                "session/cancel" => {
                    let command = Command::Stop {
                        mode: Some(StopMode::Force),
                        worker_only: false,
                    };
                    let session_id = params["sessionId"].as_str().map(str::to_owned);
                    app.sessions()
                        .send(RoutedCommand {
                            session_id,
                            command,
                        })
                        .await?;
                    reply("result", json!({ "cancelled": true }));
                }
                "session/prompt" => {
                    let named = params["sessionId"].as_str().map(str::to_owned);
                    let session = named.unwrap_or_else(new_session);
                    remember(&session);
                    let prompt = prompt_text(params);
                    if prompt.trim().is_empty() {
                        let error = json!({ "code": -32602, "message": "prompt is required" });
                        reply("error", error);
                        continue;
                    }
                    let command = Command::Run(Box::new(RunCommand {
                        prompt,
                        session_id: Some(session.clone()),
                        ..RunCommand::default()
                    }));
                    let run = app.sessions().send(RoutedCommand {
                        session_id: Some(session),
                        command,
                    });
                    runs.spawn(async move {
                        let done = run.await.and_then(|done| done.into_json());
                        let Some(id) = id else { return };
                        match done {
                            Ok(result) => write(json!({
                                "id": id,
                                "result": { "stopReason": "end_turn", "result": result },
                            })),
                            Err(error) => write(json!({
                                "id": id,
                                "error": { "code": -32000, "message": error.message },
                            })),
                        }
                    });
                }
                other => {
                    let message = format!("Method not found: {other}");
                    reply("error", json!({ "code": -32601, "message": message }));
                }
            }
        }
        Ok(())
    }
    .await;
    while runs.join_next().await.is_some() {}
    drop(subscription);
    outcome
}
