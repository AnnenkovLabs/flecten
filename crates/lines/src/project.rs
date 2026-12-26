//! A project that Lines works in, on this computer or on a linked one.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::DaemonLink;
use serde_json::{Value, json};

/// The usual limit of a request to the daemon.
pub(crate) const REQUEST: Duration = Duration::from_secs(20);

#[derive(Clone)]
enum Route {
    /// An open workspace of this daemon, by its id.
    Workspace(String),
    /// A project of a computer linked to this server, by its path there.
    Computer(String),
}

/// Sends commands to the runtime of a project.
#[derive(Clone)]
pub(crate) struct Project {
    daemon: Arc<dyn DaemonLink>,
    route: Route,
    signal: Abort,
}

impl Project {
    pub fn workspace(daemon: Arc<dyn DaemonLink>, id: String, signal: Abort) -> Self {
        Self {
            daemon,
            route: Route::Workspace(id),
            signal,
        }
    }

    pub fn computer(daemon: Arc<dyn DaemonLink>, path: String, signal: Abort) -> Self {
        Self {
            daemon,
            route: Route::Computer(path),
            signal,
        }
    }

    /// Runs a command and gives its answer; a refused command is an error. `args` is an object
    /// whose null fields are left out.
    pub fn send(&self, kind: &str, args: Value) -> BoxFuture<'static, Result<JsonObject>> {
        let mut command = JsonObject::from_iter([("type".to_owned(), Value::from(kind))]);
        if let Value::Object(args) = args {
            command.extend(args.into_iter().filter(|(_, value)| !value.is_null()));
        }
        let (path, body) = match &self.route {
            Route::Workspace(id) => (
                format!("/v1/workspaces/{id}/commands"),
                Value::Object(command),
            ),
            Route::Computer(project) => (
                "/v1/server/calls".to_owned(),
                json!({ "project": project, "command": command }),
            ),
        };
        let limit = self.daemon.command_timeout(kind, REQUEST);
        let signal = self.signal.with_timeout(limit);
        let reply = self.daemon.call("POST", path, Some(body), signal);
        Box::pin(async move {
            let Value::Object(reply) = reply.await? else {
                return Err(Error::invalid("reply is not an object"));
            };
            if reply.get("ok") == Some(&Value::Bool(true)) {
                return Ok(reply);
            }
            let message = reply.get("error").and_then(Value::as_str);
            Err(Error::invalid(
                message.unwrap_or("The command was refused."),
            ))
        })
    }
}
