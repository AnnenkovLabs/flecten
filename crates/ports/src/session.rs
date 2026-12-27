//! One chat session: the handle that takes commands and tells events.

use fl_base::{BoxFuture, Result};
use fl_events::{Command, Event, Message, RunResult, UsagePrice};
use fl_proto::session_state::SessionState;
use serde::Serialize;
use serde_json::Value;

use crate::{EventListener, SessionOptions, Subscription};

/// What a command of a session answers.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandReply {
    /// The end of the run that `Command::Run` started.
    Run(Box<RunResult>),
    /// The run has the id of one that already started, so nothing happened.
    Duplicate,
    /// The record of any other command.
    Json(Value),
}

impl CommandReply {
    /// The end of the run; `None` for a duplicate and for other commands.
    pub fn into_run(self) -> Option<RunResult> {
        match self {
            Self::Run(result) => Some(*result),
            _ => None,
        }
    }

    /// The answer as a client gets it.
    pub fn into_json(self) -> Result<Value> {
        match self {
            Self::Run(result) => serde_json::to_value(result).map_err(|error| {
                fl_base::Error::internal(format!("The run result is not JSON: {error}"))
            }),
            Self::Duplicate => Ok(serde_json::json!({ "duplicate": true })),
            Self::Json(value) => Ok(value),
        }
    }
}

/// What a session does now, read without waiting.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SessionPeek {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<SessionState>,
    pub running: bool,
    pub turns: u64,
    /// Messages in the queue.
    pub queue: usize,
    /// Approvals and questions that wait for the user.
    pub approvals: usize,
    /// Background commands.
    pub jobs: usize,
}

/// Changes options in place.
pub type SessionUpdate = Box<dyn FnOnce(&mut SessionOptions) + Send>;

/// One session: a Worker, a Talker with its Worker, a single agent or a subagent.
pub trait SessionHandle: Send + Sync {
    /// Runs a command. `Command::Run` ends with its run, every other command soon.
    fn send(&self, command: Command) -> BoxFuture<'static, Result<CommandReply>>;

    fn subscribe(&self, listener: EventListener) -> Subscription;

    /// Changes options. During a run, what the run already uses changes after it.
    fn update(&self, change: SessionUpdate);

    /// A run, a background command or a subagent is in progress.
    fn is_busy(&self) -> bool;

    /// A run is in progress; background commands alone do not count.
    fn is_running(&self) -> bool;

    fn peek(&self) -> SessionPeek;

    /// Whether a tool call of this session waits for the approval or question.
    fn waits_for(&self, approval_id: &str) -> bool;

    /// `None` before the first run of a new chat.
    fn session_id(&self) -> Option<String>;

    fn history(&self) -> Vec<Message>;

    /// Books a request made beside the runs of the session. `receipt` is a `usage` or
    /// `usage.unavailable` event of it.
    fn account_usage(&self, _receipt: Event, _price: UsagePrice) {}

    /// Adds messages at the end of the history of an idle session.
    fn append_history(&self, messages: Vec<Message>);

    /// Writes down what happened so far, without waiting for work in progress.
    fn flush(&self) -> BoxFuture<'static, Result<()>>;

    /// Waits until no compaction rewrites the history of the idle session.
    fn settled(&self) -> BoxFuture<'static, ()>;

    /// Stops everything and frees what the session holds.
    fn dispose(&self) -> BoxFuture<'static, ()>;

    /// The same, but open terminals go on and belong to the next handle of this session. Tells
    /// whether there are any, and so whether that handle has to be made.
    fn release(&self) -> BoxFuture<'static, bool> {
        let end = self.dispose();
        Box::pin(async move {
            end.await;
            false
        })
    }
}
