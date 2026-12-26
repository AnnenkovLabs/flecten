//! Which model a chat uses.

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_proto::model_choice::{ModelChoice, ModelSelected};

/// The models of the chats of a workspace.
pub trait ModelSelection: Send + Sync {
    /// The settings with the model of the chat in place; without a chat, those for a new one.
    fn config(&self, session_id: Option<&str>) -> Arc<HarnessConfig>;

    /// The model the chat was given or started with.
    fn choice(&self, session_id: &str) -> Option<ModelChoice>;

    /// Whether the chat has a Talker and a Worker.
    fn conversation(&self, session_id: Option<&str>) -> bool;

    /// Makes the chat a single agent, because another agent wrote its brief.
    fn direct(&self, session_id: &str);

    /// Reads an address in the form `provider/model`; one that is not configured is an error.
    fn parse(&self, address: &str) -> Result<ModelChoice>;

    /// Gives a chat its model and writes that down. The caller publishes the returned event.
    fn select(
        &self,
        session_id: &str,
        choice: ModelChoice,
    ) -> BoxFuture<'static, Result<ModelSelected>>;
}
