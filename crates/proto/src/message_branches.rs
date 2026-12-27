//! Edited messages and the branches they create.

use serde::{Deserialize, Serialize};

use crate::check::{count, ensure, join, len, strings};
use crate::inline_images::is_image_label;
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(HistoryAttachmentKind {
    Audio = "audio", Video = "video", Image = "image", Pdf = "pdf", Text = "text", Folder = "folder", File = "file",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryAttachment {
    pub id: String,
    pub name: String,
    pub kind: HistoryAttachmentKind,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline_image_labels: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageVersion {
    pub message_id: String,
    pub current: u64,
    pub variants: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<HistoryAttachment>>,
}

/// Payload of `history.edited`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEdited {
    pub session_id: String,
    pub branch_id: String,
    pub parent_branch_id: String,
    pub message_id: String,
    pub target_sequence: u64,
}

/// Payload of `history.selected`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySelected {
    pub session_id: String,
    pub branch_id: String,
}

impl Validate for HistoryAttachment {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        len(&self.name, 1, 512, path, "name")?;
        let labels = self
            .inline_image_labels
            .iter()
            .flatten()
            .all(|l| is_image_label(l));
        ensure(labels, path, "inlineImageLabels", "Invalid string")
    }
}

impl Validate for MessageVersion {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.message_id, 1, usize::MAX, path, "messageId")?;
        ensure(
            self.current > 0,
            path,
            "current",
            "Expected a positive number",
        )?;
        count(self.variants.len(), 1, usize::MAX, path, "variants")?;
        strings(&self.variants, usize::MAX, 1, usize::MAX, path, "variants")?;
        self.attachments.validate(&join(path, "attachments"))
    }
}

impl Validate for HistoryEdited {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.branch_id, 1, usize::MAX, path, "branchId")?;
        len(
            &self.parent_branch_id,
            1,
            usize::MAX,
            path,
            "parentBranchId",
        )?;
        len(&self.message_id, 1, usize::MAX, path, "messageId")?;
        ensure(
            self.target_sequence > 0,
            path,
            "targetSequence",
            "Expected a positive number",
        )
    }
}

impl Validate for HistorySelected {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.branch_id, 1, usize::MAX, path, "branchId")
    }
}

parsed!(
    HistoryAttachment,
    MessageVersion,
    HistoryEdited,
    HistorySelected
);
