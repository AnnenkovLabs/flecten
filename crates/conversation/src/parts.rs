//! What a chat needs from the crates above.

use std::sync::Arc;

use fl_delegation::progress::OpenModelStream;
use fl_events::Event;
use fl_proto_services::lines::LinesTaskMode;
use fl_session::SessionParts;

use crate::question::AskModel;

/// Puts the line that sent a message into the event of the run it started, and gives the way the
/// line wants the work done.
pub type MarkDelegation = Arc<dyn Fn(&mut Event) -> Option<LinesTaskMode> + Send + Sync>;

/// What every chat is made with. Cloning is cheap.
#[derive(Clone)]
pub struct ChatParts {
    pub session: SessionParts,
    pub mark_delegation: MarkDelegation,
    /// Asks how far a task is.
    pub open_model_stream: OpenModelStream,
    /// Answers questions of the Worker.
    pub ask_model: AskModel,
}
