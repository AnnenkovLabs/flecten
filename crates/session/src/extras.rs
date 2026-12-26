//! What comes with a prompt.

use fl_events::attachment::AttachmentSnapshot;
use fl_events::command::RunCommand;
use fl_events::context_reference::ContextReference;
use fl_events::message_time::Surface;
use fl_events::queue::QueueItem;
use fl_proto::actor::Actor;
use fl_proto::difficulty::Difficulty;
use fl_proto::inline_images::InlineImage;
use fl_proto_services::chats::StartedBy;

/// Where a run comes from and what it carries beside its text.
#[derive(Debug, Clone, Default)]
pub(crate) struct RunExtras {
    /// Item of the queue the run delivers.
    pub queue_id: Option<String>,
    /// Goes on with a task that a crash interrupted.
    pub resumed: bool,
    /// Goes on with stopped or failed work without a new message.
    pub continuation: bool,
    /// Started by the harness.
    pub internal: bool,
    pub actor: Option<Actor>,
    pub orchestrator: Option<String>,
    pub started_by: Option<StartedBy>,
    /// Answers a click in a generated summary, without any tools.
    pub summary_wake: bool,
    /// When a queued message was written.
    pub written_at: Option<i64>,
    pub voice_share: Option<u8>,
    pub surface: Option<Surface>,
    pub difficulty: Option<Difficulty>,
    pub contexts: Vec<ContextReference>,
    pub inline_images: Option<Vec<InlineImage>>,
    pub attachment_snapshot: Option<AttachmentSnapshot>,
}

impl RunExtras {
    /// Those of a command.
    pub fn of_command(command: &RunCommand) -> Self {
        Self {
            queue_id: None,
            resumed: command.resumed,
            continuation: command.continuation,
            internal: command.internal,
            actor: command.actor,
            orchestrator: command.orchestrator.clone(),
            started_by: command.started_by.clone(),
            summary_wake: command.summary_wake,
            written_at: None,
            voice_share: command.voice_share,
            surface: command.surface,
            difficulty: command.difficulty,
            contexts: command.contexts.clone().unwrap_or_default(),
            inline_images: command.inline_images.clone(),
            attachment_snapshot: command.attachment_snapshot.clone(),
        }
    }

    /// Those of a queued message.
    pub fn of_item(item: &QueueItem) -> Self {
        Self {
            queue_id: Some(item.id.clone()),
            actor: item.actor,
            orchestrator: item.orchestrator.clone(),
            written_at: i64::try_from(item.created_at).ok(),
            voice_share: item.voice_share,
            surface: item.surface,
            contexts: item.contexts.clone().unwrap_or_default(),
            attachment_snapshot: item.attachment_snapshot.clone(),
            ..Self::default()
        }
    }
}
