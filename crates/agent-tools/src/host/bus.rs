//! The `CommandBus` of the app: commands go to the server, actions to the window.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::{CommandBus, CommandServer, OnDrop, Reply, Subscription, codes};
use fl_proto::agent_ui::{AgentUiAction, AgentUiEvent, AgentUiResult};
use serde_json::Value;
use tokio::sync::oneshot;

use super::{AgentHost, locked};

const UI_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(super) struct Bus {
    server: Arc<Mutex<Option<Arc<dyn CommandServer>>>>,
    waiting: Arc<Mutex<HashMap<String, oneshot::Sender<AgentUiResult>>>>,
}

/// Forgets a waiting action however its future ends.
struct Waiting(
    Arc<Mutex<HashMap<String, oneshot::Sender<AgentUiResult>>>>,
    String,
);

impl Drop for Waiting {
    fn drop(&mut self) {
        locked(&self.0).remove(&self.1);
    }
}

const PERSON_ONLY: [&str; 2] = ["browser", "browser.library"];

fn not_attached() -> Error {
    Error::new(
        codes::NOT_ATTACHED,
        "Flecten is not open, so this action is unavailable.",
    )
}

impl CommandBus for AgentHost {
    fn attach(&self, server: Arc<dyn CommandServer>) -> Subscription {
        *locked(&self.bus.server) = Some(server);
        let slot = self.bus.server.clone();
        OnDrop::new(Box::new(move || *locked(&slot) = None))
    }

    fn attached(&self) -> bool {
        locked(&self.bus.server).is_some()
    }

    fn command(&self, name: &str, args: JsonObject) -> BoxFuture<'static, Result<Reply>> {
        // These reach the saved logins of the browser and its control.
        if PERSON_ONLY.contains(&name) {
            let refused = format!("Only the person can use {name}.");
            return Box::pin(async move { Err(Error::invalid(refused)) });
        }
        match locked(&self.bus.server).clone() {
            Some(server) => server.command(name, args),
            None => Box::pin(async { Err(not_attached()) }),
        }
    }

    fn ui(
        &self,
        session_id: &str,
        action: AgentUiAction,
        signal: Abort,
    ) -> BoxFuture<'static, Result<JsonObject>> {
        let server = locked(&self.bus.server).clone();
        let waiting = self.bus.waiting.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let server = server.ok_or_else(not_attached)?;
            signal.check()?;
            let id = fl_base::hash::uuid();
            let (send, receive) = oneshot::channel();
            locked(&waiting).insert(id.clone(), send);
            let _entry = Waiting(waiting, id.clone());
            let event = AgentUiEvent {
                id,
                session_id,
                sent_at: fl_base::time::now_ms(),
                action,
            };
            let mut message = JsonObject::new();
            message.insert("type".into(), "agent.ui".into());
            if let Value::Object(fields) =
                serde_json::to_value(event).map_err(|error| Error::internal(error.to_string()))?
            {
                message.extend(fields);
            }
            server.broadcast(Value::Object(message));
            let unanswered = || Error::new(codes::NO_WINDOW, "No Flecten window answered.");
            let result = tokio::select! {
                reason = signal.cancelled() => return Err(reason),
                result = tokio::time::timeout(UI_TIMEOUT, receive) => {
                    result.ok().and_then(Result::ok).ok_or_else(unanswered)?
                }
            };
            if !result.ok {
                return Err(Error::internal(
                    result
                        .error
                        .unwrap_or_else(|| "The window could not do this.".to_owned()),
                ));
            }
            Ok(result.data.unwrap_or_default())
        })
    }

    fn answer(&self, result: AgentUiResult) {
        if let Some(waiting) = locked(&self.bus.waiting).remove(&result.id) {
            // The tool may have stopped waiting a moment ago.
            let _ = waiting.send(result);
        }
    }

    fn broadcast(&self, message: Value) {
        if let Some(server) = locked(&self.bus.server).clone() {
            server.broadcast(message);
        }
    }
}
