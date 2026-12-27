//! What a session can be told to do.

use fl_proto::actor::Actor;
use fl_proto::compaction::CompactAction;
use fl_proto::difficulty::Difficulty;
use fl_proto::inline_images::InlineImage;
use fl_proto::question::QuestionAnswer;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::subagents::ChatPost;
use fl_proto_services::chats::StartedBy;

use crate::approval::ApprovalChoice;
use crate::attachment::AttachmentSnapshot;
use crate::context_reference::ContextReference;
use crate::message_time::Surface;
use crate::module_surface::ModuleSurfaceInput;
use crate::queue::QueueItemMode;

/// The message that continues interrupted work.
pub const RESUME_PROMPT: &str = "/continue";

/// Starts a run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunCommand {
    pub prompt: String,
    pub reasoning: Option<ReasoningEffort>,
    /// Share of the characters that came from voice input, 0 to 100.
    pub voice_share: Option<u8>,
    pub surface: Option<Surface>,
    /// Absent keeps the mode already in force for the chat.
    pub difficulty: Option<Difficulty>,
    pub session_id: Option<String>,
    pub attachments: Option<Vec<String>>,
    pub attachment_snapshot: Option<AttachmentSnapshot>,
    pub contexts: Option<Vec<ContextReference>>,
    pub inline_images: Option<Vec<InlineImage>>,
    /// Id the client picked for this send; the same id twice starts one run.
    pub client_id: Option<String>,
    /// The run continues an interrupted one.
    pub resumed: bool,
    /// The run continues the active work silently without adding a user message to the thread.
    pub continuation: bool,
    pub internal: bool,
    /// Sent from a chat beside the one in front: the run leaves the focus where it is.
    pub background: bool,
    pub actor: Option<Actor>,
    /// The chat that leads this one, when its agent wrote the message.
    pub orchestrator: Option<String>,
    /// Set on the first run of a chat another chat started.
    pub started_by: Option<StartedBy>,
    /// A summary event may wake the model to converse, without any tools.
    pub summary_wake: bool,
}

/// Leaves a message for later or for the running turn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueueAdd {
    pub text: String,
    pub mode: Option<QueueItemMode>,
    pub actor: Option<Actor>,
    pub orchestrator: Option<String>,
    /// Share of the characters that came from voice input, 0 to 100.
    pub voice_share: Option<u8>,
    pub surface: Option<Surface>,
    pub attachments: Option<Vec<String>>,
    pub attachment_snapshot: Option<AttachmentSnapshot>,
    pub contexts: Option<Vec<ContextReference>>,
    pub inline_images: Option<Vec<InlineImage>>,
    /// Id the client picked; adding the same id again returns the existing item.
    pub id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopMode {
    Graceful,
    Force,
}

/// Which side of a checkpoint to restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreTarget {
    Before,
    After,
}

/// Puts files back to a checkpoint.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RestoreCommand {
    pub id: String,
    pub expected_session_id: Option<String>,
    pub target: Option<RestoreTarget>,
    /// Overwrite files edited after the checkpoint.
    pub force: bool,
    /// Also restore flecten.config.json, .flecten/ and .env files; off unless the user asks.
    pub include_protected: bool,
    pub paths: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Run(Box<RunCommand>),
    /// `worker_only` leaves the conversation itself running.
    Stop {
        mode: Option<StopMode>,
        worker_only: bool,
    },
    Status,
    ModulesInvoke(Box<ModuleSurfaceInput>),
    QueueAdd(Box<QueueAdd>),
    QueueEdit {
        id: String,
        text: String,
    },
    /// Keeps a waiting message from going out while the user rewrites it, or lets it go.
    QueueHold {
        id: String,
        held: bool,
    },
    QueueRemove {
        id: String,
    },
    QueueSend {
        id: String,
    },
    ApprovalRespond {
        id: String,
        decision: ApprovalChoice,
        feedback: Option<String>,
    },
    ApprovalAllowAll {
        ids: Vec<String>,
    },
    ApprovalDenyAll {
        ids: Vec<String>,
    },
    QuestionRespond {
        id: String,
        answers: Vec<QuestionAnswer>,
        note: Option<String>,
        actor: Option<Actor>,
        orchestrator: Option<String>,
    },
    QuestionDismiss {
        id: String,
        note: Option<String>,
    },
    CheckpointList,
    CheckpointDiff {
        id: String,
    },
    CheckpointRestore(Box<RestoreCommand>),
    ToolCancel {
        call_id: String,
    },
    PlanSet {
        active: bool,
        approved: Option<String>,
    },
    SubagentMessage {
        message: ChatPost,
    },
    SubagentStop {
        id: String,
    },
    JobsList,
    JobsStop {
        id: String,
    },
    /// Without `action` it compacts.
    ContextCompact {
        focus: Option<String>,
        action: Option<CompactAction>,
    },
}

impl Command {
    /// The name on the wire and in messages.
    pub fn name(&self) -> &'static str {
        match self {
            Command::Run(_) => "run",
            Command::Stop { .. } => "stop",
            Command::Status => "status",
            Command::ModulesInvoke(_) => "modules.invoke",
            Command::QueueAdd(_) => "queue.add",
            Command::QueueEdit { .. } => "queue.edit",
            Command::QueueHold { .. } => "queue.hold",
            Command::QueueRemove { .. } => "queue.remove",
            Command::QueueSend { .. } => "queue.send",
            Command::ApprovalRespond { .. } => "approval.respond",
            Command::ApprovalAllowAll { .. } => "approval.allowAll",
            Command::ApprovalDenyAll { .. } => "approval.denyAll",
            Command::QuestionRespond { .. } => "question.respond",
            Command::QuestionDismiss { .. } => "question.dismiss",
            Command::CheckpointList => "checkpoint.list",
            Command::CheckpointDiff { .. } => "checkpoint.diff",
            Command::CheckpointRestore(_) => "checkpoint.restore",
            Command::ToolCancel { .. } => "tool.cancel",
            Command::PlanSet { .. } => "plan.set",
            Command::SubagentMessage { .. } => "subagent.message",
            Command::SubagentStop { .. } => "subagent.stop",
            Command::JobsList => "jobs.list",
            Command::JobsStop { .. } => "jobs.stop",
            Command::ContextCompact { .. } => "context.compact",
        }
    }

    /// Whether it answers a tool call that waits for the user.
    pub fn is_waiter(&self) -> bool {
        matches!(
            self,
            Command::ApprovalRespond { .. }
                | Command::ApprovalAllowAll { .. }
                | Command::ApprovalDenyAll { .. }
                | Command::QuestionRespond { .. }
                | Command::QuestionDismiss { .. }
        )
    }
}

/// A command addressed to one session; without `session_id` it goes to the focused session.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutedCommand {
    pub session_id: Option<String>,
    pub command: Command,
}
