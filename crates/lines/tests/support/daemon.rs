//! A daemon that opens every project and gives commands to a closure.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::DaemonLink;
use serde_json::{Value, json};

use super::lock;

type Answer = Arc<dyn Fn(Value) -> BoxFuture<'static, Result<Value>> + Send + Sync>;

#[derive(Default)]
pub struct Daemon {
    answer: Mutex<Option<Answer>>,
    commands: Mutex<Vec<Value>>,
    /// Computers linked to this server.
    pub computers: Mutex<Vec<Value>>,
    /// Folders of the workspaces that are open.
    pub open: Mutex<Vec<String>>,
    /// What `/v1/flamewake` says; without it there is no answer.
    pub flamewake: Mutex<Option<Value>>,
    /// Requests to Flamewake that change something.
    pub desktop: Mutex<Vec<(String, Value)>>,
}

impl Daemon {
    /// How projects answer commands from now on. Without it they agree to everything.
    pub fn answers<F>(&self, answer: impl Fn(Value) -> F + Send + Sync + 'static)
    where
        F: Future<Output = Value> + Send + 'static,
    {
        *lock(&self.answer) = Some(Arc::new(move |command| {
            let reply = answer(command);
            Box::pin(async move { Ok(reply.await) })
        }));
    }

    /// The commands projects got.
    pub fn commands(&self) -> Vec<Value> {
        lock(&self.commands).clone()
    }

    /// The kinds of the commands projects got.
    pub fn kinds(&self) -> Vec<String> {
        let commands = self.commands();
        let kinds = commands.iter().map(|command| command["type"].as_str());
        kinds
            .map(|kind| kind.unwrap_or_default().to_owned())
            .collect()
    }
}

impl DaemonLink for Daemon {
    fn known(&self) -> bool {
        true
    }

    fn call(
        &self,
        method: &'static str,
        path: String,
        body: Option<Value>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<Value>> {
        let body = body.unwrap_or_default();
        let reply: BoxFuture<'static, Result<Value>> = match path.as_str() {
            "/v1/server/computers" => {
                let computers = lock(&self.computers).clone();
                Box::pin(async move { Ok(json!({ "computers": computers })) })
            }
            "/v1/workspaces" if method == "GET" => {
                let open = lock(&self.open).clone();
                let open = open
                    .iter()
                    .map(|cwd| json!({ "cwd": cwd, "projectless": false }));
                let open: Vec<_> = open.collect();
                Box::pin(async move { Ok(json!({ "workspaces": open })) })
            }
            "/v1/workspaces" => {
                let cwd = &body["cwd"];
                let workspace = json!({ "id": "ws", "cwd": cwd, "lines": false });
                Box::pin(async move { Ok(json!({ "workspace": workspace })) })
            }
            "/v1/flamewake" => {
                let state = lock(&self.flamewake).clone();
                Box::pin(async move { state.ok_or_else(|| Error::invalid("No answer.")) })
            }
            path if path.starts_with("/v1/flamewake/") => {
                lock(&self.desktop).push((format!("{method} {path}"), body));
                Box::pin(async { Ok(json!({ "id": "screen" })) })
            }
            _ => {
                let command = match path.as_str() {
                    "/v1/server/calls" => body["command"].clone(),
                    _ => body,
                };
                lock(&self.commands).push(command.clone());
                match &*lock(&self.answer) {
                    Some(answer) => answer(command),
                    None => Box::pin(async { Ok(json!({ "ok": true })) }),
                }
            }
        };
        Box::pin(async move {
            tokio::select! {
                reply = reply => reply,
                reason = signal.cancelled() => Err(reason),
            }
        })
    }

    fn command_timeout(&self, _kind: &str, otherwise: Duration) -> Duration {
        otherwise
    }
}

/// The answer to `status` of a running task that waits for these approvals.
pub fn status(approvals: Vec<Value>) -> Value {
    json!({
        "ok": true,
        "info": { "accessMode": "agent" },
        "state": {
            "running": true,
            "sessionState": { "phase": "running", "approvals": approvals },
        },
    })
}
