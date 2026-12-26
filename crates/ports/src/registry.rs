//! The tools of a session as the loop sees them.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use fl_base::BoxFuture;
use fl_events::provider::ToolSchema;
use fl_events::{Message, ToolCall, ToolResult};

use crate::{Tool, ToolContext, ToolLimits, ToolLoading, ToolSource};

/// A call whose arguments are repaired, checked and complete.
#[derive(Clone)]
pub struct PreparedCall {
    /// The call under the canonical name of its tool with the final arguments.
    pub call: ToolCall,
    pub tool: Arc<dyn Tool>,
    /// The name or the arguments had to be corrected.
    pub repaired: bool,
}

/// Tools whose description lists what is connected now. A chat keeps the text it sent first.
pub const LIVE_TEXT_TOOLS: [&str; 2] = ["tool_search", "chats"];

/// Gives a tool another definition, or `None` to leave it alone.
pub type ReshapeTool<'a> = &'a (dyn Fn(&Arc<dyn Tool>) -> Option<Arc<dyn Tool>> + 'a);

/// Tools with what is loaded of those that wait behind `tool_search`.
///
/// Methods that give a registry return a view with its own loaded tools, or the same registry when
/// nothing would change.
pub trait ToolRegistry: Send + Sync {
    /// A view for one chat or role that starts with the tools its messages loaded.
    fn for_session(self: Arc<Self>, messages: &[Message]) -> Arc<dyn ToolRegistry>;

    /// A view for a model that leaves these tools waiting.
    fn for_model(self: Arc<Self>, waits_up_to: ToolLoading) -> Arc<dyn ToolRegistry>;

    /// A view with these descriptions by tool name; what the tools do follows the current state.
    fn keep_texts(self: Arc<Self>, texts: &BTreeMap<String, String>) -> Arc<dyn ToolRegistry>;

    /// A view that does not send these tools to the model; policy checks still find them.
    fn hide_specs(self: Arc<Self>, names: &HashSet<String>) -> Arc<dyn ToolRegistry>;

    /// A view with some definitions rewritten.
    fn reshape(self: Arc<Self>, transform: ReshapeTool<'_>) -> Arc<dyn ToolRegistry>;

    /// A view without these tools.
    fn without(self: Arc<Self>, names: &HashSet<String>) -> Arc<dyn ToolRegistry>;

    /// The last loading level that waits behind `tool_search`; `None` where every tool is ready.
    fn waits_up_to(&self) -> Option<ToolLoading> {
        None
    }

    /// Limits for the calls from now on.
    fn set_limits(&self, limits: ToolLimits);

    /// Whether the model gets the tool only after it loads it.
    fn waits(&self, name: &str) -> bool;

    /// Whether the tool waits and is not loaded, so it cannot be called.
    fn unloaded(&self, name: &str) -> bool;

    /// Loaded waiting tools in the order they were loaded.
    fn loaded_tools(&self) -> Vec<String>;

    /// Loads waiting tools; unknown names are skipped.
    fn load(&self, names: &[String]);

    /// Loads the tool that a refused call named, so that the next call works.
    fn load_refused(&self, result: &ToolResult);

    /// Loads what the call of `name` opened. Only the tools of Flecten itself may open others, and
    /// a failed call opens nothing. Where no tool waits for another there is nothing to do.
    fn load_opened(&self, _name: &str, _result: &ToolResult) {}

    /// A tool by its exact name.
    fn get(&self, name: &str) -> Option<Arc<dyn Tool>>;

    /// All tools in the order of registration, `tool_search` last.
    fn list(&self) -> Vec<Arc<dyn Tool>>;

    /// The name of the tool a model meant, or `name` itself.
    fn canonical_name(&self, name: &str) -> String;

    /// Why the tool may not be used; `None` allows it.
    fn authorize(&self, name: &str, context: &ToolContext) -> Option<String>;

    /// What a request carries: the ready tools, then the loaded ones, so a load only appends.
    fn specs(&self) -> Vec<ToolSchema>;

    /// The tools a load never changes, for judging whether a prompt prefix changed.
    fn static_specs(&self) -> Vec<ToolSchema>;

    /// Every tool that waits, loaded or not, for protocols that defer natively.
    fn waiting_specs(&self) -> Vec<ToolSchema>;

    /// Repairs and checks a call before hooks and authorization see it. The error is what the model
    /// gets; nothing is loaded yet.
    fn prepare(&self, call: &ToolCall) -> Result<PreparedCall, Box<ToolResult>>;

    /// Runs a prepared call with retries, timeout, log and excerpt. Failures are in the result.
    fn run(&self, call: PreparedCall, context: ToolContext) -> BoxFuture<'static, ToolResult>;

    /// Whether the named tool can change something; false for an unknown one.
    fn is_mutating(&self, name: &str) -> bool {
        self.get(name).is_some_and(|tool| tool.spec().mutating)
    }

    /// Where the named tool comes from; built-in for an unknown one.
    fn source(&self, name: &str) -> ToolSource {
        self.get(name)
            .map_or(ToolSource::Builtin, |tool| tool.spec().source)
    }
}
