use std::collections::HashSet;

use fl_proto::actor::Actor;
use fl_proto::check::{count, ensure, join, len, strings};
use fl_proto::{Issue, Validate};
use serde::{Deserialize, Serialize};

pub use fl_proto::session_state::{QueueMode as QueueItemMode, QueueState as QueueItemState};

use crate::attachment::AttachmentSnapshot;
use crate::context_reference::{ContextReference, check_context_references};
use crate::message_time::{Surface, check_voice_share};

/// A message of the user that has not reached the model yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub text: String,
    pub mode: QueueItemMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<Actor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orchestrator: Option<String>,
    pub created_at: u64,
    /// When the user sent it into the running turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispatched_at: Option<u64>,
    /// Paths of files; never an empty list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_snapshot: Option<AttachmentSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contexts: Option<Vec<ContextReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_share: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<Surface>,
    pub state: QueueItemState,
}

impl Validate for QueueItem {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        len(&self.text, 1, usize::MAX, path, "text")?;
        if let Some(attachments) = &self.attachments {
            count(attachments.len(), 1, usize::MAX, path, "attachments")?;
            strings(attachments, usize::MAX, 1, usize::MAX, path, "attachments")?;
        }
        self.attachment_snapshot
            .validate(&join(path, "attachmentSnapshot"))?;
        check_context_references(
            self.contexts.as_deref().unwrap_or_default(),
            &join(path, "contexts"),
        )?;
        check_voice_share(self.voice_share, path)
    }
}

/// What the sender of a message decides.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewQueueItem {
    pub text: String,
    /// `Queue` when absent.
    pub mode: Option<QueueItemMode>,
    pub attachments: Option<Vec<String>>,
    /// Id of the client; the same message sent twice stays one item.
    pub id: Option<String>,
    pub contexts: Option<Vec<ContextReference>>,
    pub attachment_snapshot: Option<AttachmentSnapshot>,
    pub actor: Option<Actor>,
    pub voice_share: Option<u8>,
    pub surface: Option<Surface>,
    pub orchestrator: Option<String>,
}

/// The queue as the project folder keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SerializedQueue {
    pub version: u32,
    pub items: Vec<QueueItem>,
}

impl Validate for SerializedQueue {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.version == 1,
            path,
            "version",
            "Invalid input: expected 1",
        )?;
        self.items.validate(&join(path, "items"))?;
        let ids: HashSet<&str> = self.items.iter().map(|item| item.id.as_str()).collect();
        ensure(
            ids.len() == self.items.len(),
            path,
            "",
            "queue item ids must be unique",
        )
    }
}
