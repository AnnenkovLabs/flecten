//! The journals of all sessions of a workspace.

use fl_base::{BoxFuture, Result};
use fl_events::Event;
use fl_events::event::TitleSource;
use fl_events::storage::{EventEnvelope, ForkSessionOptions, SessionListOptions, SessionSummary};
use serde::{Deserialize, Serialize};

/// An event of a journal with its time in epoch milliseconds, when it is known.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TimedEvent {
    #[serde(flatten)]
    pub event: Event,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
}

/// A session that went to the trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedSession {
    pub id: String,
    /// Its folder there.
    pub trash: String,
}

/// Reads and writes journals, through the storage service of a module where there is one.
pub trait SessionLogs: Send + Sync {
    /// Adds an event to the journal of its session, with secrets removed.
    fn persist(&self, event: Event) -> BoxFuture<'_, Result<()>>;

    /// The journal as it is, with every branch.
    fn envelopes<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<Vec<EventEnvelope>>>;

    /// The events of the selected branch; empty for an unknown session.
    fn read<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<Vec<TimedEvent>>>;

    /// Newest first.
    fn list(&self, options: SessionListOptions) -> BoxFuture<'_, Result<Vec<SessionSummary>>>;

    /// Changes the title. One of the model never replaces one of the user.
    fn rename<'a>(
        &'a self,
        session_id: &'a str,
        title: &'a str,
        source: TitleSource,
    ) -> BoxFuture<'a, Result<SessionSummary>>;

    /// Moves the session to the trash. Close it before.
    fn delete<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<DeletedSession>>;

    fn fork<'a>(
        &'a self,
        session_id: &'a str,
        options: ForkSessionOptions,
    ) -> BoxFuture<'a, Result<SessionSummary>>;

    /// Waits until the session list knows everything written so far.
    fn indexed(&self) -> BoxFuture<'_, Result<()>>;

    /// Closes the files of a session.
    fn close<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<()>>;
}
