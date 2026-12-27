//! Attachments as the journal keeps them: metadata here, the bytes in the folder of the session.

use fl_proto::check::{count, ensure, join, len, opt_len, utf16_len};
use fl_proto::inline_images::{ImageLabelAllocator, InlineImage};
pub use fl_proto::message_branches::HistoryAttachmentKind;
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use crate::number::opt_count;

pub fn max_attachment_bytes(media_type: &str) -> u64 {
    if media_type.starts_with("audio/") {
        50 * 1024 * 1024
    } else {
        10 * 1024 * 1024
    }
}
pub const MAX_TOOL_FILES: usize = 40;
pub const MAX_VIDEO_FILES: usize = 241;
pub const MAX_ATTACHMENT_FILES: usize = 5;
const MAX_BLOCKS: usize = 100;
const MAX_BLOCK_UNITS: usize = 250_000;

str_enum!(
    /// What a chat can take as a file.
    AttachmentMediaType {
        Png = "image/png", Jpeg = "image/jpeg", Webp = "image/webp", Gif = "image/gif", Avif = "image/avif",
        Pdf = "application/pdf",
        Mpeg = "audio/mpeg", Wav = "audio/wav", Flac = "audio/flac", Ogg = "audio/ogg", Mp4 = "audio/mp4",
        Aac = "audio/aac", Webm = "audio/webm",
    }
);

impl AttachmentMediaType {
    /// The type with this exact name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|kind| kind.as_str() == name)
    }
}

/// Durable metadata only; the binary payload stays in the session's artifact directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentReference {
    /// SHA-256 of the bytes, 64 lowercase hex digits. It names a file, so it must be validated.
    pub id: String,
    pub media_type: AttachmentMediaType,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline: Option<InlineImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_seconds: Option<f64>,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub estimated_tokens: Option<u64>,
}

/// One thing the user attached: the files and text blocks it became.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentEntry {
    pub name: String,
    pub kind: HistoryAttachmentKind,
    pub size: u64,
    pub media_indexes: Vec<usize>,
    pub block_indexes: Vec<usize>,
}

/// Everything that went with one message, so that it can be sent again after the files changed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AttachmentSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recordings: Option<Vec<crate::message::Recording>>,
    pub media: Vec<AttachmentReference>,
    pub blocks: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<AttachmentEntry>>,
}

/// 64 lowercase hex digits.
pub(crate) fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Validate for AttachmentReference {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        check_reference(self, path)
    }
}

fn check_reference(reference: &AttachmentReference, path: &str) -> Result<(), Issue> {
    ensure(is_sha256(&reference.id), path, "id", "Invalid string")?;
    ensure(
        reference
            .at_seconds
            .is_none_or(|time| time.is_finite() && time >= 0.),
        path,
        "atSeconds",
        "Expected a non-negative timestamp",
    )?;
    let limit = max_attachment_bytes(reference.media_type.as_str());
    let size = (1..=limit).contains(&reference.bytes);
    ensure(
        size,
        path,
        "bytes",
        &format!("Expected a number from 1 to {limit}"),
    )?;
    reference.inline.clone().validate(&join(path, "inline"))?;
    opt_len(&reference.name, 1, 255, path, "name")?;
    ensure(
        reference.estimated_tokens != Some(0),
        path,
        "estimatedTokens",
        "Expected a positive number",
    )
}

/// Checks the attachments of one message at `key` below `path`.
pub(crate) fn check_attachments(
    list: Option<&[AttachmentReference]>,
    path: &str,
    key: &str,
    limit: usize,
) -> Result<(), Issue> {
    let list = list.unwrap_or_default();
    count(list.len(), 0, limit, path, key)?;
    let path = join(path, key);
    list.iter()
        .enumerate()
        .try_for_each(|(i, item)| check_reference(item, &join(&path, &i.to_string())))
}

impl Validate for AttachmentSnapshot {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        check_attachments(Some(&self.media), path, "media", MAX_ATTACHMENT_FILES)?;
        count(
            self.recordings.as_deref().unwrap_or_default().len() + self.media.len(),
            0,
            MAX_ATTACHMENT_FILES,
            path,
            "recordings",
        )?;
        for video in self.recordings.iter().flatten() {
            len(&video.path, 1, MAX_BLOCK_UNITS, path, "recordings")?;
            ensure(
                crate::media::recording_type(std::path::Path::new(&video.path))
                    .is_some_and(|mime| mime.starts_with("video/") && mime == video.media_type),
                path,
                "recordings",
                "Expected a video file",
            )?;
        }
        count(self.blocks.len(), 0, MAX_BLOCKS, path, "blocks")?;
        let blocks = self
            .blocks
            .iter()
            .all(|block| utf16_len(block) <= MAX_BLOCK_UNITS);
        ensure(
            blocks,
            path,
            "blocks",
            "Too long: expected at most 250000 characters",
        )?;
        let entries = self.entries.as_deref().unwrap_or_default();
        count(entries.len(), 0, MAX_BLOCKS, path, "entries")?;
        for entry in entries {
            len(&entry.name, 1, 512, path, "entries")?;
            count(
                entry.media_indexes.len(),
                0,
                MAX_ATTACHMENT_FILES,
                path,
                "entries",
            )?;
            count(entry.block_indexes.len(), 0, MAX_BLOCKS, path, "entries")?;
            let known = entry
                .media_indexes
                .iter()
                .all(|index| *index < self.media.len())
                && entry
                    .block_indexes
                    .iter()
                    .all(|index| *index < self.blocks.len());
            ensure(known, path, "", "Invalid saved attachment indexes")?;
        }
        Ok(())
    }
}

parsed!(AttachmentReference, AttachmentSnapshot);

/// Older edits could reuse a label. The first owner keeps it and the journal stays as it is.
pub fn distinct_image_labels(media: &[AttachmentReference]) -> Vec<AttachmentReference> {
    let label = |item: &AttachmentReference| {
        item.inline
            .as_ref()?
            .label
            .clone()
            .filter(|label| !label.is_empty())
    };
    let labels: Vec<String> = media.iter().filter_map(label).collect();
    let mut claim =
        ImageLabelAllocator::new(&[], &labels.iter().map(String::as_str).collect::<Vec<_>>());
    let mut media = media.to_vec();
    for item in &mut media {
        if let Some(label) = label(item)
            && let Some(inline) = &mut item.inline
        {
            inline.label = Some(claim.allocate(Some(&label)));
        }
    }
    media
}
