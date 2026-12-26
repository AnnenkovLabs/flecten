//! What happens in a session. The journal keeps every event for years, so reading takes whatever an
//! older version wrote, and an event of a newer version stays as it is.

mod kind;
mod origin;
mod payload;
mod read;
mod validate;
mod write;

use fl_proto::compaction::CompactionProgress;

pub use kind::{EVENT_TYPES, EventKind};
pub use origin::{MessageOrigin, StartedByLine};
pub use payload::{
    CompactionSource, ContextCompacted, ErrorEvent, MessageDisplay, MessageFinished, NoticeApplied,
    RetryFailureKind, RunRole, SessionStarted, SteerApplied, SummaryStage, TitleSource,
    UsagePurpose, UsageSource,
};

/// What a run emits: the session adds its id.
pub type LoopEvent = EventKind;

/// Something that happened in a session.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Empty only for an error outside any session.
    pub session_id: String,
    pub kind: EventKind,
}

impl Event {
    pub fn new(session_id: &str, kind: EventKind) -> Self {
        Self {
            session_id: session_id.into(),
            kind,
        }
    }

    /// The session, unless it is an error outside any.
    pub fn session(&self) -> Option<&str> {
        (!self.session_id.is_empty()).then_some(self.session_id.as_str())
    }

    /// The type on the wire, such as `tool.started`.
    pub fn name(&self) -> &str {
        self.kind.name()
    }
}

impl From<ErrorEvent> for EventKind {
    fn from(error: ErrorEvent) -> Self {
        EventKind::Error(Box::new(error))
    }
}

impl From<CompactionProgress> for EventKind {
    fn from(progress: CompactionProgress) -> Self {
        EventKind::ContextCompaction(progress)
    }
}
