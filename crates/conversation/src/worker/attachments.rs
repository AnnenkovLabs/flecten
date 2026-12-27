//! Files of the user on their way through the Talker to the Worker.

use std::path::{Path, PathBuf};

use fl_base::markdown::markdown_data;
use fl_base::paths::{resolve_from, session_paths};
use fl_base::{BoxFuture, Result};
use fl_events::attachment::{AttachmentReference, AttachmentSnapshot, MAX_ATTACHMENT_FILES};
use fl_events::{Event, EventKind, ImagePart};
use fl_ports::SessionOptions;
use fl_prompt::{AttachmentOptions, LoadedAttachments, load_attachments};
use indexmap::IndexMap;

use super::tool::WorkerAttachment;

const TRACKED: usize = 64;

/// The files of a task as the Worker gets them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Attached {
    /// The list for the prompt, with what the Talker says of each file.
    note: Option<String>,
    /// Files that the session of the Worker loads itself.
    pub paths: Option<Vec<String>>,
    /// Files that are kept only with the chat.
    pub snapshot: Option<AttachmentSnapshot>,
}

impl Attached {
    /// `text` with the list of files after it.
    pub fn with_note(&self, text: &str) -> String {
        match &self.note {
            Some(note) => format!("{text}\n\n{note}"),
            None => text.to_owned(),
        }
    }
}

/// What the user attached in this chat, by every path the Talker may know it under.
#[derive(Debug, Clone)]
pub(crate) struct AttachmentRelay {
    cwd: PathBuf,
    parent_id: String,
    kept: IndexMap<PathBuf, AttachmentReference>,
    /// Paths of commands whose events have not come yet.
    sent: Vec<PathBuf>,
}

impl AttachmentRelay {
    pub fn restore(cwd: &Path, parent_id: &str, events: &[Event]) -> Self {
        let mut relay = Self {
            cwd: cwd.to_owned(),
            parent_id: parent_id.to_owned(),
            kept: IndexMap::new(),
            sent: Vec::new(),
        };
        for event in events {
            relay.note(&event.kind);
        }
        relay
    }

    /// The files of a message that the Talker is about to get.
    pub fn note_paths(&mut self, paths: &[String]) {
        for path in paths {
            self.sent.push(resolve_from(&self.cwd, path.as_ref()));
        }
        let extra = self.sent.len().saturating_sub(TRACKED);
        self.sent.drain(..extra);
    }

    /// Takes in an event of the Talker.
    pub fn note(&mut self, event: &EventKind) {
        let (attachments, snapshot) = match event {
            EventKind::SessionStarted(started) => {
                (&started.attachments, &started.attachment_snapshot)
            }
            EventKind::SteerApplied(applied) => {
                (&applied.attachments, &applied.attachment_snapshot)
            }
            _ => return,
        };
        let kept = snapshot.as_ref().map(|snapshot| &snapshot.media);
        let Some(media) = attachments.as_ref().or(kept) else {
            return;
        };
        let Ok(paths) = session_paths(&self.cwd, &self.parent_id) else {
            return;
        };
        for reference in media.clone() {
            let named = |path: &PathBuf| {
                let name = path.file_name().map(|name| name.to_string_lossy());
                reference.name.is_some() && name.as_deref() == reference.name.as_deref()
            };
            let source = self.sent.iter().position(named);
            let kept = paths.attachments.join(format!("{}.bin", reference.id));
            self.keep(kept, reference.clone());
            if let Some(source) = source {
                let source = self.sent.remove(source);
                self.keep(source, reference);
            }
        }
    }

    fn keep(&mut self, path: PathBuf, reference: AttachmentReference) {
        self.kept.shift_remove(&path);
        self.kept.insert(path, reference);
        if self.kept.len() > TRACKED {
            self.kept.shift_remove_index(0);
        }
    }

    /// Gives the files that the Talker chose to the Worker. `options` are those of the Worker.
    pub fn resolve(
        &self,
        items: Vec<WorkerAttachment>,
        worker_id: &str,
        options: &SessionOptions,
    ) -> BoxFuture<'static, Result<Attached>> {
        let mut chosen: IndexMap<PathBuf, WorkerAttachment> = IndexMap::new();
        for item in items {
            let path = resolve_from(&self.cwd, item.path.as_ref());
            match chosen.get_mut(&path) {
                Some(known) => known.comment = known.comment.take().or(item.comment),
                None => {
                    chosen.insert(path, item);
                }
            }
        }
        let files: Vec<File> = chosen
            .into_iter()
            .map(|(path, item)| File {
                kept: self.kept.get(&path).cloned(),
                path,
                item,
            })
            .collect();
        let (parent_id, worker_id) = (self.parent_id.clone(), worker_id.to_owned());
        let options = options.clone();
        Box::pin(async move {
            if files.is_empty() {
                return Ok(Attached::default());
            }
            hand_over(files, parent_id, worker_id, options).await
        })
    }
}

struct File {
    path: PathBuf,
    item: WorkerAttachment,
    kept: Option<AttachmentReference>,
}

impl File {
    /// Whether only the copy of the chat is left, or was meant from the start.
    async fn is_gone(&self) -> bool {
        self.path.extension().is_some_and(|end| end == "bin")
            || !tokio::fs::metadata(&self.path)
                .await
                .is_ok_and(|found| found.is_file())
    }
}

async fn hand_over(
    files: Vec<File>,
    parent_id: String,
    worker_id: String,
    options: SessionOptions,
) -> Result<Attached> {
    let lines: Vec<String> = files
        .iter()
        .map(|file| match &file.item.comment {
            Some(comment) => format!("- {}: {comment}", file.item.path),
            None => format!("- {}", file.item.path),
        })
        .collect();
    let note = Some(format!("# Attached files\n{}", lines.join("\n")));
    let media = options.load_media.as_ref().zip(options.save_media.as_ref());
    let mut parts: Vec<ImagePart> = Vec::new();
    let mut paths = Vec::new();
    for file in files {
        match (&file.kept, media) {
            (Some(kept), Some((load, _))) if file.is_gone().await => {
                let loaded = load(parent_id.clone(), vec![kept.clone()]).await?;
                // The Worker gets a new prompt, so the place in the user's text means nothing there.
                parts.extend(loaded.into_iter().map(|part| ImagePart {
                    inline: None,
                    ..part
                }));
            }
            _ => paths.push(file.item.path),
        }
    }
    let Some((load, save)) = media.filter(|_| !parts.is_empty()) else {
        return Ok(Attached {
            note,
            paths: (!paths.is_empty()).then_some(paths),
            snapshot: None,
        });
    };
    let loaded = if paths.is_empty() {
        LoadedAttachments::default()
    } else {
        let options = AttachmentOptions {
            cwd: options.cwd.clone(),
            audio_types: options.audio_types.clone(),
            modalities: options.modalities.as_deref().cloned(),
            describe_images: options.vision.is_some(),
            ..AttachmentOptions::default()
        };
        load_attachments(&paths, options).await?
    };
    parts.extend(loaded.parts);
    parts.truncate(MAX_ATTACHMENT_FILES);
    let kept = save(worker_id.clone(), parts.clone(), MAX_ATTACHMENT_FILES).await?;
    if !kept.is_empty() {
        parts = load(worker_id, kept.clone()).await?;
    }
    let mut blocks = loaded.blocks;
    blocks.extend(parts.iter().map(media_block));
    Ok(Attached {
        note,
        paths: None,
        snapshot: Some(AttachmentSnapshot {
            recordings: Some(loaded.recordings).filter(|v| !v.is_empty()),
            media: kept,
            blocks,
            entries: None,
        }),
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
