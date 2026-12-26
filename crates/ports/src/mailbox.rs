//! Messages between a chat and its subagents.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_proto::str_enum;
use fl_proto::subagents::Participant;
use serde::{Deserialize, Serialize};

/// The messages one side gets. `fl-delegation` has the implementation.
pub trait Mailbox: Send + Sync {
    /// Whether messages wait to be read.
    fn pending(&self) -> bool;

    /// Whether the user paused its owner.
    fn paused(&self) -> bool;

    /// Whether the owner may talk to other subagents.
    fn peers_allowed(&self) -> bool;

    /// Waits while the owner is paused.
    fn checkpoint(&self, signal: Abort) -> BoxFuture<'_, Result<()>>;

    /// Takes news of subagents and up to four messages, as text for the model; empty without any.
    fn notices(&self) -> String;

    /// Closes the mailbox of a subagent that is about to finish. False when something waits to be
    /// read, and then it stays open.
    fn close_if_empty(&self) -> bool;
}

str_enum!(ChatRequestOperation { Send = "send", History = "history", Receive = "receive", List = "list" });

/// What an agent does with its messages, through `task` or `chat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequest {
    pub operation: ChatRequestOperation,
    /// The other side, by id or name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    /// Message the history ends before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

/// The messages of a subagent, as its own session uses them.
pub trait ChildChat: Send + Sync {
    /// The subagent.
    fn participant(&self) -> Participant;

    fn inbox(&self) -> Arc<dyn Mailbox>;

    /// Runs a request and gives the text for the model.
    fn execute(&self, request: ChatRequest, signal: Abort) -> BoxFuture<'static, Result<String>>;
}
