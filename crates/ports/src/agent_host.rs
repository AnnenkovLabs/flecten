//! How tools that run Flecten itself reach the app and its window.

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Result};
use fl_proto::agent_ui::{AgentUiAction, AgentUiResult};
use serde_json::Value;

use crate::{Reply, Subscription};

/// What the command server of the app gives to the bus once it runs.
pub trait CommandServer: Send + Sync {
    /// Runs a command as if the user had sent it, and tells the interface what changed.
    fn command(&self, name: &str, args: JsonObject) -> BoxFuture<'static, Result<Reply>>;

    /// Sends a message to every window.
    fn broadcast(&self, message: Value);
}

/// Runs commands of the app and actions in its window. It exists before the server does, and a run
/// without a window never attaches one.
pub trait CommandBus: Send + Sync {
    /// Connects the server until the handle is dropped.
    fn attach(&self, server: Arc<dyn CommandServer>) -> Subscription;

    fn attached(&self) -> bool;

    /// Runs a command with `args` as its fields. Fails with `NOT_ATTACHED` without a server.
    fn command(&self, name: &str, args: JsonObject) -> BoxFuture<'static, Result<Reply>>;

    /// Does something in the open window and gives what the window answers. Fails with `NO_WINDOW`
    /// when none does within 8 seconds.
    fn ui(
        &self,
        session_id: &str,
        action: AgentUiAction,
        signal: Abort,
    ) -> BoxFuture<'static, Result<JsonObject>>;

    /// Takes the answer of a window; answers after the first one are ignored.
    fn answer(&self, result: AgentUiResult);

    /// Sends a message to every window; nothing happens without a server.
    fn broadcast(&self, message: Value);
}
