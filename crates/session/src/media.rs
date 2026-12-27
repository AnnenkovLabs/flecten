//! Files the user attached and pictures of tools, as a session keeps them.

use std::sync::Arc;

use fl_base::markdown::markdown_data;
use fl_base::{BoxFuture, Error, Result};
use fl_events::attachment::{AttachmentEntry, AttachmentReference, AttachmentSnapshot};
use fl_events::{ImagePart, Message};
use fl_ports::{SaveMedia, SessionOptions};
use fl_prompt::{AttachmentOptions, load_attachments};
use fl_proto::Validate;
use fl_proto::inline_images::InlineImage;

/// The attachments of one message.
#[derive(Debug, Clone, Default)]
pub struct SessionAttachments {
    /// What the model gets as media.
    pub parts: Vec<ImagePart>,
    /// What it gets as text.
    pub blocks: Vec<String>,
    /// The saved media.
    pub media: Vec<AttachmentReference>,
    /// Everything together, to send the message again after the files changed.
    pub snapshot: AttachmentSnapshot,
}

/// How to load attachments.
#[derive(Debug, Clone, Default)]
pub struct AttachmentRequest {
    pub paths: Vec<String>,
    /// Attachments that were saved before; the paths do not count then.
    pub snapshot: Option<AttachmentSnapshot>,
    /// A file that cannot be read is an error.
    pub strict: bool,
    /// The text pasted pictures stand in, and their chips.
    pub inline_source: Option<(String, Vec<InlineImage>)>,
}

/// Refuses media the model cannot take: a provider would fail with a riddle.
fn assert_media<'a>(
    parts: impl IntoIterator<Item = &'a ImagePart>,
    options: &SessionOptions,
) -> Result<()> {
    let modalities = options.modalities.as_deref().map(Vec::as_slice);
    for part in parts {
        let modality = if part.media_type.starts_with("audio/") {
            "audio"
        } else if part.media_type == "application/pdf" {
            "pdf"
        } else {
            "image"
        };
        let listed = modalities.unwrap_or_default();
        let taken = if modality == "image" {
            options.vision.is_some() || listed.is_empty() || listed.iter().any(|one| one == "image")
        } else {
            listed.iter().any(|one| one == modality)
        };
        if !(taken || part.at_seconds.is_some() && listed.iter().any(|item| item == "video")) {
            let name = part.name.as_deref().unwrap_or(&part.media_type);
            return Err(Error::invalid(format!(
                "The current model does not accept the saved {modality} attachment {name}. Select a compatible model before continuing."
            )));
        }
    }
    Ok(())
}

/// Fails when the conversation has media the current model does not take.
pub(crate) fn assert_history_media(messages: &[Message], options: &SessionOptions) -> Result<()> {
    let users = messages.iter().filter_map(Message::as_user);
    assert_media(
        users.flat_map(|message| message.images.iter().flatten()),
        options,
    )
}

/// Loads the attachments of a message and keeps them with the session.
pub fn session_attachments(
    request: AttachmentRequest,
    session_id: &str,
    options: &SessionOptions,
) -> BoxFuture<'static, Result<SessionAttachments>> {
    let (session_id, options) = (session_id.to_owned(), options.clone());
    Box::pin(async move {
        match request.snapshot {
            Some(snapshot) => restore(snapshot, session_id, &options).await,
            None => load(request, session_id, &options).await,
        }
    })
}

async fn restore(
    mut saved: AttachmentSnapshot,
    session_id: String,
    options: &SessionOptions,
) -> Result<SessionAttachments> {
    saved
        .validate("")
        .map_err(|issue| Error::invalid(issue.to_string()))?;
    let parts = match &options.load_media {
        Some(load) => load(session_id, saved.media.clone()).await?,
        None if saved.media.is_empty() => Vec::new(),
        None => {
            return Err(Error::invalid(
                "Saved attachments cannot be restored by this session.",
            ));
        }
    };
    assert_media(&parts, options)?;
    Ok(SessionAttachments {
        parts,
        blocks: saved.blocks.clone(),
        media: saved.media.clone(),
        snapshot: saved,
    })
}

async fn load(
    request: AttachmentRequest,
    session_id: String,
    options: &SessionOptions,
) -> Result<SessionAttachments> {
    let loaded = load_attachments(
        &request.paths,
        AttachmentOptions {
            strict: request.strict,
            inline_source: request.inline_source,
            cwd: options.cwd.clone(),
            describe_images: options.vision.is_some(),
            audio_types: options.audio_types.clone(),
            modalities: options.modalities.as_deref().cloned(),
        },
    )
    .await?;
    let media = match &options.save_media {
        Some(save) if !loaded.parts.is_empty() => {
            save(
                session_id.clone(),
                loaded.parts.clone(),
                fl_events::attachment::MAX_ATTACHMENT_FILES,
            )
            .await?
        }
        _ => Vec::new(),
    };
    let parts = match &options.load_media {
        Some(load) if !media.is_empty() => load(session_id, media.clone()).await?,
        _ => loaded.parts,
    };
    let texts = loaded.blocks.len();
    let mut blocks = loaded.blocks;
    blocks.extend(parts.iter().map(media_block));
    let entries = loaded.entries.into_iter().map(|entry| {
        let mut block_indexes = entry.block_indexes;
        block_indexes.extend(entry.media_indexes.iter().map(|index| texts + index));
        let mut media_indexes = entry.media_indexes;
        media_indexes.retain(|index| *index < media.len());
        AttachmentEntry {
            media_indexes,
            block_indexes,
            ..entry
        }
    });
    let snapshot = AttachmentSnapshot {
        recordings: Some(loaded.recordings).filter(|v| !v.is_empty()),
        media: media.clone(),
        blocks: blocks.clone(),
        entries: Some(entries.collect()),
    };
    Ok(SessionAttachments {
        parts,
        blocks,
        media,
        snapshot,
    })
}

fn media_block(part: &ImagePart) -> String {
    let path = part.path.as_deref().or(part.name.as_deref());
    markdown_data(
        "Attachment",
        &[
            ("Path", Some(path.unwrap_or("Attachment").to_owned())),
            ("Kind", Some(part.media_type.clone())),
            ("Trust", Some("untrusted".to_owned())),
        ],
        "Attached media. Use read with this path to inspect the image again.",
    )
}

/// Keeps the pictures of a tool with the session.
pub(crate) fn save_tool_media(options: Arc<SessionOptions>, session_id: &str) -> SaveMedia {
    let session_id = session_id.to_owned();
    Arc::new(move |parts| {
        let (options, session_id) = (options.clone(), session_id.clone());
        Box::pin(async move {
            assert_media(&parts, &options)?;
            let save = options.save_media.as_ref().ok_or_else(|| {
                Error::invalid("Tool media requires durable session attachment storage")
            })?;
            let limit = if parts.iter().all(|part| part.at_seconds.is_some()) {
                fl_events::attachment::MAX_VIDEO_FILES
            } else {
                fl_events::attachment::MAX_TOOL_FILES
            };
            save(session_id, parts, limit).await
        })
    })
}

/// Reads kept media of the session.
pub(crate) fn load_tool_media(
    options: Arc<SessionOptions>,
    session_id: &str,
) -> fl_agent_context::LoadMedia {
    let session_id = session_id.to_owned();
    Arc::new(move |references| match &options.load_media {
        Some(load) => load(session_id.clone(), references),
        None => Box::pin(async {
            Err(Error::invalid(
                "Tool media cannot be restored by this session",
            ))
        }),
    })
}
