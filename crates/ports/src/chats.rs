//! Chats that an agent leads.

use fl_base::{Abort, BoxFuture};
use fl_events::ToolResult;
use fl_proto_services::chats::ChatsArgs;

/// Runs the `chats` tool: a chat starts others on models of its choice, reads and steers them.
pub trait LedChats: Send + Sync {
    /// `leader` is the chat that calls. Failures are in the result.
    fn execute(
        &self,
        leader: &str,
        args: ChatsArgs,
        signal: Abort,
    ) -> BoxFuture<'static, ToolResult>;
}
