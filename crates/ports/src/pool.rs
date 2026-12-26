//! All sessions of a workspace.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_events::command::RunCommand;
use fl_events::context_reference::ContextReference;
use fl_events::{Event, Message, RoutedCommand, RunResult};
use fl_proto::summary_interaction::SummaryInteraction;
use serde::Serialize;

use crate::{
    CommandReply, EventListener, SessionHandle, SessionOptions, SessionPeek, SessionUpdate,
    Subscription,
};

/// An event with its place in the stream of its session.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StampedEvent {
    #[serde(flatten)]
    pub event: Event,
    pub seq: u64,
    pub timestamp: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_started_at: Option<i64>,
}

/// Receives every event of every session with its number.
pub type StampedListener = Arc<dyn Fn(&StampedEvent) + Send + Sync>;

/// What a window needs to show a run it did not see from the start.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalReplay {
    pub session_id: String,
    /// The current or last run, with the task progress it took over.
    pub events: Vec<StampedEvent>,
    /// Highest number sent so far; live events up to it are already in `events`.
    pub seq: u64,
    pub running: bool,
}

/// What one open session does.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionActivity {
    pub session_id: String,
    #[serde(flatten)]
    pub peek: SessionPeek,
}

/// Changes the options of every open session; gets the id of each, `None` for a new chat.
pub type PoolUpdate = Arc<dyn Fn(Option<&str>, &mut SessionOptions) + Send + Sync>;

/// Makes the handle of a session: `None` for a new chat, an id to restore one.
pub trait SessionFactory: Send + Sync {
    fn create(
        &self,
        session_id: Option<String>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>>;

    /// How many runs may go on at the same time.
    fn max_active(&self) -> usize;

    /// Brings settings, tools and instructions up to date before a run reads them.
    fn before_run(&self, session_id: Option<String>) -> BoxFuture<'static, Result<()>>;

    /// Frees what else belongs to an idle session that was closed to save memory.
    fn on_evict(&self, session_id: String) -> BoxFuture<'static, ()>;

    /// Current keys, for cleaning what is replayed.
    fn secrets(&self) -> Vec<String>;
}

/// Keeps other runs of a chat out while its history is changed. Dropping it lets them in again.
pub trait HistoryHold: Send + Sync {
    /// Starts the run that takes the place of the old one.
    fn run(&self, command: RunCommand) -> BoxFuture<'static, Result<Option<RunResult>>>;
}

/// Tells which sessions nobody touched since a recovery began. Dropping it ends the recovery.
pub trait RecoveryWatch: Send + Sync {
    /// Whether the session is still as the recovery found it.
    fn untouched(&self, session_id: &str) -> bool;
}

/// A session kept open for work beside its runs, until this is dropped.
pub struct HeldHandle {
    pub handle: Arc<dyn SessionHandle>,
    pub _hold: Box<dyn Send>,
}

/// The open sessions. Each has its own run, queue, approvals and terminals.
pub trait SessionPool: Send + Sync {
    /// The session with this id, opened if need be. Refused while its history is changing.
    fn hold_handle(&self, _session_id: String) -> BoxFuture<'static, Result<HeldHandle>> {
        Box::pin(async { Err(Error::invalid("No active session.")) })
    }

    /// Sends a command to the session it names, else to the one in front. A run fails with
    /// `TASK_LIMIT` when too many go on.
    fn send(&self, command: RoutedCommand) -> BoxFuture<'static, Result<CommandReply>>;

    /// Events of all sessions, cleaned of keys.
    fn subscribe(&self, listener: EventListener) -> Subscription;

    fn subscribe_stamped(&self, listener: StampedListener) -> Subscription;

    fn replay(&self, session_id: &str) -> JournalReplay;

    /// Sends an event of the app to the listeners. It is not written down here.
    fn publish(&self, event: Event);

    fn activity(&self) -> Vec<SessionActivity>;

    /// Whether anything runs in any session.
    fn is_busy(&self) -> bool;

    /// Whether the session does anything: a run, a background command or a subagent.
    fn busy(&self, session_id: &str) -> bool;

    /// Whether the session would refuse an internal run: one goes on or messages are queued.
    fn running(&self, session_id: &str) -> bool;

    /// Whether any session waits for the approval or question.
    fn waits_for(&self, approval_id: &str) -> bool;

    /// The session in front.
    fn focused(&self) -> Option<String>;

    /// History of the session in front.
    fn history(&self) -> Vec<Message>;

    /// Changes options of all open sessions.
    fn update(&self, change: PoolUpdate);

    /// Changes options of one session; nothing happens when it is not open.
    fn update_session(&self, session_id: &str, change: SessionUpdate);

    /// Writes down what happened so far in one session or in all.
    fn flush(&self, session_id: Option<String>) -> BoxFuture<'static, Result<()>>;

    /// Stops a session and frees its handle.
    fn close(&self, session_id: String) -> BoxFuture<'static, Result<()>>;

    /// Closes an idle session so that its history can change. Fails while it works, waits or has
    /// queued messages.
    fn hold_history(&self, session_id: String) -> BoxFuture<'static, Result<Box<dyn HistoryHold>>>;

    fn begin_recovery(&self) -> Box<dyn RecoveryWatch>;

    /// Goes on with an interrupted session while `allowed` says so. True once the run started.
    fn resume(
        &self,
        session_id: String,
        prompt: String,
        allowed: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> BoxFuture<'static, Result<bool>>;

    /// Takes what the user did in a generated summary.
    fn receive_summary_interaction(
        &self,
        session_id: &str,
        summary_id: &str,
        event: SummaryInteraction,
    );

    /// Takes the waiting actions in summaries as a reference for the next message.
    fn take_summary_context(&self, session_id: &str) -> Option<ContextReference>;

    fn dispose(&self) -> BoxFuture<'static, ()>;
}
