//! What goes into a run of the agent loop and what comes out.

use fl_events::attachment::{AttachmentReference, AttachmentSnapshot};
use fl_events::context_reference::ContextReference;
use fl_events::event::NoticeApplied;
use fl_events::message_time::Surface;
use fl_events::{EventKind, ImagePart, Message, Usage, UserMessage};
use fl_proto::actor::Actor;
use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

use crate::EventSink;

/// A message for a run that already goes on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SteeringMessage {
    pub text: String,
    /// A notice of the harness, such as a finished job, instead of words somebody typed.
    pub notice: bool,
    pub actor: Option<Actor>,
    /// Chat of the agent that wrote it.
    pub orchestrator: Option<String>,
    /// Item of the queue it came from.
    pub queue_id: Option<String>,
    /// When it was written; a busy run takes it later.
    pub written_at: Option<i64>,
    /// Share of the text that was spoken, 0 to 100.
    pub voice_share: Option<f64>,
    pub surface: Option<Surface>,
    /// What was typed, for the thread; `text` may also carry attachments.
    pub display: Option<String>,
    pub attachments: Vec<ImagePart>,
    pub attachment_refs: Vec<AttachmentReference>,
    pub attachment_snapshot: Option<AttachmentSnapshot>,
    pub contexts: Vec<ContextReference>,
}

str_enum!(
    /// Why the loop ended.
    LoopStop {
        /// The model called `done`.
        Done = "done",
        /// The model answered without a tool call.
        End = "end",
        Stopped = "stopped", MaxTurns = "max_turns", Budget = "budget",
    }
);

/// What the model said when it called `done`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoneReport {
    pub summary: String,
    pub evidence: Vec<String>,
}

/// The end of a run of the loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopResult {
    pub stop_reason: LoopStop,
    pub summary: String,
    pub turns: u32,
    pub usage: Usage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<DoneReport>,
    /// Text of the last answer.
    pub last_text: String,
    /// The whole conversation, the new part included.
    pub messages: Vec<Message>,
}

/// Adds a notice of the harness to a conversation and records it, so a reopened chat replays it.
pub fn push_synthetic_notice(messages: &mut Vec<Message>, text: &str, emit: &EventSink) {
    messages.push(Message::User(Box::new(UserMessage {
        content: text.to_owned(),
        synthetic: true,
        ..UserMessage::default()
    })));
    emit(EventKind::NoticeApplied(Box::new(NoticeApplied {
        text: text.to_owned(),
        internal: Some(true),
        ..NoticeApplied::default()
    })));
}

str_enum!(
    /// What the reply of a run has to be.
    ResponseFormat {
        /// A report for a chat that delegated the work.
        Summary = "summary",
        /// JSON for the harness.
        Structured = "structured",
        /// A chat with a person; it may end in Markdown.
        Conversation = "conversation",
        Plain = "plain",
    }
);

str_enum!(
    /// How a run goes in circles.
    StuckKind {
        ShellRepeat = "shell_repeat", ReadRepeat = "read_repeat", PollRepeat = "poll_repeat",
        ToolErrorRepeat = "tool_error_repeat", OscillatingCycle = "oscillating_cycle",
        EditPingPong = "edit_ping_pong",
    }
);

/// A piece of a system prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptTextPart {
    pub text: String,
    /// Text of the product that is known to be English and needs no translation.
    pub english: bool,
    /// Changes from turn to turn, so it stands after the cached part.
    pub dynamic: bool,
    /// Stands in the cached part, but a change of it alone does not renew the prompt.
    pub session_frozen: bool,
}
