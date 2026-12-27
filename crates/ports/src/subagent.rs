//! Subagents: starting them, and the session each of them runs in.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::Message;
use fl_events::approval::PermissionRule;
use fl_events::subagent::{SubagentBudget, SubagentChildResult, SubagentRunResult, SubagentSpec};
use fl_proto::model_choice::ModelChoice;
use fl_proto::str_enum;
use fl_proto::subagents::SubagentInfo;
use serde_json::Value;

use crate::{
    ApprovalGate, BoundarySource, ChatRequest, Checkpoints, ChildChat, EventSink, Mailbox,
    PermissionEngine, PermissionIntent, RunBudget, RunClock, ShellCheckpoints, ToolContext,
};

/// The folder a subagent works in, with what is bound to it.
#[derive(Clone)]
pub struct ParentFolder {
    pub cwd: PathBuf,
    pub checkpoints: Option<Arc<dyn Checkpoints>>,
    pub shell_checkpoints: Option<Arc<dyn ShellCheckpoints>>,
    pub security: Option<BoundarySource>,
    pub env: Arc<BTreeMap<String, String>>,
}

/// Why the parent may not use a tool; `None` lets the subagent use it too.
pub type AuthorizeForParent = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// One run of a subagent. What comes from the parent is absent when the harness itself starts it.
#[derive(Clone)]
pub struct SubagentChildRequest {
    pub spec: Arc<SubagentSpec>,
    /// Id the session of the subagent gets, so whoever takes `on_event` knows whose events they
    /// are; it makes one of its own without it.
    pub session_id: Option<String>,
    pub system_prompt: String,
    pub messages: Vec<Message>,
    pub allowed_tools: Vec<String>,
    pub permissions: Vec<PermissionRule>,
    pub budget: SubagentBudget,
    /// What the parent told about the task, as a part of the system prompt.
    pub parent_context: Option<String>,
    pub signal: Abort,

    pub task_budget: Option<Arc<dyn RunBudget>>,
    /// Model of the calling role, for a subagent without one of its own.
    pub parent_model: Option<ModelChoice>,
    /// The task has the difficulty Flash; every other one is already in the assignment.
    pub flash: bool,
    /// The time the parent has left.
    pub clock: Option<Arc<dyn RunClock>>,
    pub chat: Option<Arc<dyn ChildChat>>,
    /// Gets what happens in the session of the subagent.
    pub on_event: Option<EventSink>,
    pub parent_permissions: Option<Arc<dyn PermissionEngine>>,
    pub parent_approvals: Option<Arc<dyn ApprovalGate>>,
    /// Session whose user answers approvals.
    pub approval_session_id: Option<String>,
    /// The child judges the project, so files of the project give it no instructions.
    pub ignores_project_rules: bool,
    /// A child that used up its budget still hands in what it has found.
    pub reports_when_cut: bool,
    pub permission_intent: Option<PermissionIntent>,
    pub parent_authorize: Option<AuthorizeForParent>,
    pub parent_folder: Option<ParentFolder>,
}

/// Runs one subagent in a session of its own. The app gives it to `fl-delegation` and `fl-review`.
pub type SubagentChildRunner = Arc<
    dyn Fn(SubagentChildRequest) -> BoxFuture<'static, Result<SubagentChildResult>> + Send + Sync,
>;

/// How a subagent runs.
#[derive(Clone)]
pub struct SubagentRunOptions {
    pub run_child: SubagentChildRunner,
    pub signal: Option<Abort>,
    pub parent_context: Option<String>,
    pub chat: Option<Arc<dyn ChildChat>>,
    /// Id for the session of the subagent.
    pub session_id: Option<String>,
    pub on_event: Option<EventSink>,
}

/// The kinds of subagents of a workspace.
pub trait SubagentRunner: Send + Sync {
    /// Runs a subagent by the id or name of its kind and checks its result. Failures are in the
    /// result.
    fn run(
        &self,
        agent: &str,
        prompt: &str,
        options: SubagentRunOptions,
    ) -> BoxFuture<'static, SubagentRunResult>;
}

/// A runner bound to the rights of one tool call.
#[derive(Clone)]
pub struct SubagentInvocation {
    pub runner: Arc<dyn SubagentRunner>,
    pub run_child: SubagentChildRunner,
    pub signal: Option<Abort>,
}

/// Binds the runner to a tool call.
pub type SubagentRunnerFactory = Arc<dyn Fn(&ToolContext) -> SubagentInvocation + Send + Sync>;

str_enum!(
    SubagentState {
        Running = "running", Paused = "paused",
        /// It takes no more messages.
        Finishing = "finishing",
        Succeeded = "succeeded", Failed = "failed", Stopped = "stopped",
    }
);

/// A subagent of a chat at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentTask {
    pub info: SubagentInfo,
    pub state: SubagentState,
    /// It may talk to other subagents.
    pub allow_peers: bool,
    /// Set once it is over.
    pub result: Option<SubagentRunResult>,
}

/// A subagent to start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubagentStart {
    /// Id or name of its kind.
    pub agent: String,
    pub prompt: String,
    pub context: Option<String>,
    /// `None` keeps the default, which allows it.
    pub allow_peers: Option<bool>,
}

/// The subagents of a chat. They belong to the chat, not to a run of it.
pub trait SubagentHost: Send + Sync {
    /// The mailbox of the parent.
    fn inbox(&self) -> Arc<dyn Mailbox>;

    /// Starts a subagent and returns at once. What goes wrong is in its result.
    fn start(
        &self,
        start: SubagentStart,
        invocation: SubagentInvocation,
        session_id: &str,
        call_id: &str,
    ) -> SubagentTask;

    /// Waits until the subagent ends or is paused, a message for the parent comes, the time is over
    /// or `signal` fires, and gives the subagent as it is then. A result taken here is not
    /// announced again.
    fn wait<'a>(
        &'a self,
        id: &'a str,
        timeout: Duration,
        signal: Abort,
    ) -> BoxFuture<'a, Result<SubagentTask>>;

    /// Waits for the end of a subagent, whatever messages come meanwhile, and gives its result. It
    /// is not announced to the parent.
    fn finish<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<SubagentRunResult>>;

    /// Sends, reads or lists messages of the parent; gives the text for the model.
    fn communicate(&self, request: ChatRequest, signal: Abort) -> BoxFuture<'_, Result<String>>;

    /// The answer of the `list` operation of the `task` tool: an array, oldest first, of the fields
    /// of `SubagentInfo` with `state`, `allowPeers` and `result`, and long texts cut.
    fn list(&self) -> Value;

    /// A subagent by id or name.
    fn get(&self, id: &str) -> Option<SubagentTask>;

    /// Pauses or continues it; false when it is over.
    fn pause(&self, id: &str, paused: bool) -> bool;

    /// Lets it talk to other subagents or not; false when it is over.
    fn allow_peers(&self, id: &str, allowed: bool) -> bool;

    /// Stops it; false when it is over.
    fn stop(&self, id: &str) -> bool;

    /// Stops it, waits for its end and removes it with its messages.
    fn delete<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>>;

    /// How many of them run or are paused.
    fn running(&self) -> usize;
}
