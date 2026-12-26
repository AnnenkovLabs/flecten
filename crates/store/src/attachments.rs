//! The files a user attached, kept by their digest in `attachments/`. A sent message never depends
//! on the original file again.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::fs::{read_bounded, write_atomic_sync};
use fl_base::hash::sha256_hex;
use fl_base::paths::session_paths;
use fl_base::{BoxFuture, Error, Result, task};
use fl_events::attachment::{
    AttachmentMediaType, AttachmentReference, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENT_FILES,
    distinct_image_labels,
};
use fl_events::{ImagePart, Message, Validate};

use crate::concurrent::map_concurrent;

/// Saves the attachments of one message and gives the references for its event. Call it before the
/// event is written.
pub fn save_session_media(
    cwd: &Path,
    session_id: &str,
    parts: Vec<ImagePart>,
) -> BoxFuture<'static, Result<Vec<AttachmentReference>>> {
    let (cwd, session_id) = (cwd.to_owned(), session_id.to_owned());
    task::blocking(
        "attachments save",
        Box::new(move || {
            let prepared = parts.iter().map(prepare).collect::<Result<Vec<_>>>()?;
            let (references, contents): (Vec<_>, Vec<_>) = prepared.into_iter().unzip();
            let references = checked(references)?;
            let folder = session_paths(&cwd, &session_id)?.attachments;
            for (reference, bytes) in references.iter().zip(contents) {
                write_atomic_sync(&file_of(&folder, reference), &bytes, Some(0o600))?;
            }
            Ok(references)
        }),
    )
}

/// Reads attachments back. One that is gone or changed is an error.
pub fn load_session_media(
    cwd: &Path,
    session_id: &str,
    references: Vec<AttachmentReference>,
) -> BoxFuture<'static, Result<Vec<ImagePart>>> {
    let (cwd, session_id) = (cwd.to_owned(), session_id.to_owned());
    task::blocking(
        "attachments load",
        Box::new(move || load(&session_paths(&cwd, &session_id)?.attachments, references)),
    )
}

/// Puts the attachments into a replayed history. Compactions come first, so only the messages that
/// stayed are read.
pub fn restore_session_media(
    cwd: &Path,
    session_id: &str,
    mut messages: Vec<Message>,
) -> BoxFuture<'static, Result<Vec<Message>>> {
    let (cwd, session_id) = (cwd.to_owned(), session_id.to_owned());
    task::blocking(
        "attachments restore",
        Box::new(move || {
            let mut users = Vec::new();
            let mut wanted = Vec::new();
            for message in &mut messages {
                if let Message::User(user) = message
                    && let Some(references) = user.attachment_refs.take()
                {
                    users.push(user);
                    wanted.push(references);
                }
            }
            if !users.is_empty() {
                let folder = session_paths(&cwd, &session_id)?.attachments;
                let images = map_concurrent(&wanted, &|refs| load(&folder, refs.clone()))?;
                for (user, images) in users.into_iter().zip(images) {
                    user.images = Some(images);
                }
            }
            Ok(messages)
        }),
    )
}

fn checked(mut references: Vec<AttachmentReference>) -> Result<Vec<AttachmentReference>> {
    if references.len() > MAX_ATTACHMENT_FILES {
        let message = format!("A message can have at most {MAX_ATTACHMENT_FILES} attachments.");
        return Err(Error::invalid(message));
    }
    let valid = references.validate("");
    valid.map_err(|issue| Error::invalid(issue.to_string()))?;
    Ok(references)
}

/// The digest names the file; `checked` made sure that it is one.
fn file_of(folder: &Path, reference: &AttachmentReference) -> PathBuf {
    folder.join(format!("{}.bin", reference.id))
}

fn prepare(part: &ImagePart) -> Result<(AttachmentReference, Vec<u8>)> {
    if part.data.len() as u64 > MAX_ATTACHMENT_BYTES.div_ceil(3) * 4 {
        return Err(Error::invalid("Attachment exceeds the 10 MiB limit."));
    }
    let bytes = STANDARD
        .decode(part.data.as_bytes())
        .map_err(|_| Error::invalid("Attachment payload is not valid base64."))?;
    let media_type = AttachmentMediaType::from_name(&part.media_type).ok_or_else(|| {
        Error::invalid(format!("Unsupported attachment type: {}", part.media_type))
    })?;
    let reference = AttachmentReference {
        id: sha256_hex(&bytes),
        media_type,
        bytes: bytes.len() as u64,
        inline: part.inline.clone(),
        name: part.name.clone().filter(|name| !name.is_empty()),
        estimated_tokens: part.estimated_tokens.filter(|tokens| *tokens > 0),
    };
    Ok((reference, bytes))
}

fn load(folder: &Path, references: Vec<AttachmentReference>) -> Result<Vec<ImagePart>> {
    let references = distinct_image_labels(&checked(references)?);
    references
        .into_iter()
        .map(|reference| {
            let path = file_of(folder, &reference);
            let bytes = read_saved(&path, &reference).map_err(|error| {
                let name = reference.name.as_ref().unwrap_or(&reference.id);
                Error::new(
                    error.code,
                    format!(
                        "Cannot restore attachment {name}: {}. Reattach the original file before continuing.",
                        error.message
                    ),
                )
            })?;
            Ok(ImagePart {
                media_type: reference.media_type.as_str().to_owned(),
                inline: reference.inline,
                path: Some(path.to_string_lossy().into_owned()),
                data: STANDARD.encode(bytes).into(),
                name: reference.name,
                estimated_tokens: reference.estimated_tokens,
            })
        })
        .collect()
}

fn read_saved(path: &Path, reference: &AttachmentReference) -> Result<Vec<u8>> {
    let info = fs::metadata(path).map_err(|error| Error::file("read", path, error))?;
    if !info.is_file() || info.len() != reference.bytes {
        return Err(Error::invalid("saved size does not match"));
    }
    let bytes = read_bounded(path, MAX_ATTACHMENT_BYTES)?;
    if sha256_hex(&bytes) != reference.id {
        return Err(Error::invalid("saved checksum does not match"));
    }
    Ok(bytes)
}
