//! What a sent message carried, and what of it goes with an edited one.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_events::attachment::{
    AttachmentEntry, AttachmentReference, AttachmentSnapshot, HistoryAttachmentKind,
    distinct_image_labels,
};
use fl_events::context_reference::{ContextReference, check_context_references};
use fl_events::message_time::Surface;
use fl_events::{Event, EventKind, Validate};
use fl_proto::inline_images::InlineImage;
use fl_proto::message_branches::HistoryAttachment;

use crate::MessageEditOptions;

/// Attachments that go with a message.
#[derive(Debug, Clone, PartialEq)]
pub enum AttachmentSource {
    /// Files to read now; one that cannot be read fails. `images` are the chips inside `text`.
    Files {
        paths: Vec<PathBuf>,
        text: String,
        images: Vec<InlineImage>,
    },
    /// What an earlier message took along.
    Saved(AttachmentSnapshot),
}

/// Loads attachments for the current model of the session with this id and keeps them with it.
pub type PrepareAttachments = Arc<
    dyn Fn(String, AttachmentSource) -> BoxFuture<'static, Result<AttachmentSnapshot>>
        + Send
        + Sync,
>;

/// A message of the user as the journal has it.
pub(crate) struct SentMessage<'a> {
    pub(crate) text: &'a str,
    pub(crate) voice_share: Option<u8>,
    pub(crate) surface: Option<Surface>,
    sequence: u64,
    snapshot: Option<&'a AttachmentSnapshot>,
    attachments: &'a [AttachmentReference],
    contexts: Option<&'a [ContextReference]>,
}

/// One thing the window shows on a message.
struct Saved<'a> {
    id: String,
    part: Part<'a>,
}

enum Part<'a> {
    Entry(AttachmentEntry),
    Context(&'a ContextReference),
}

impl<'a> SentMessage<'a> {
    /// `None` for an event that is no message of a user.
    pub(crate) fn of(event: &'a Event, sequence: u64) -> Option<Self> {
        Some(match &event.kind {
            EventKind::SessionStarted(started) => Self {
                text: &started.prompt,
                voice_share: started.voice_share,
                surface: started.surface,
                sequence,
                snapshot: started.attachment_snapshot.as_ref(),
                attachments: started.attachments.as_deref().unwrap_or_default(),
                contexts: started.contexts.as_deref(),
            },
            EventKind::SteerApplied(steer) => Self {
                text: &steer.text,
                voice_share: steer.voice_share,
                surface: steer.surface,
                sequence,
                snapshot: steer.attachment_snapshot.as_ref(),
                attachments: steer.attachments.as_deref().unwrap_or_default(),
                contexts: steer.contexts.as_deref(),
            },
            _ => return None,
        })
    }

    /// What the window shows on the message, with ids to keep or drop when it is edited.
    pub(crate) fn metadata(&self) -> Vec<HistoryAttachment> {
        let (snapshot, entries) = self.saved();
        let shown = self
            .parts(entries)
            .into_iter()
            .map(|Saved { id, part }| match part {
                Part::Entry(entry) => {
                    let media = entry
                        .media_indexes
                        .iter()
                        .filter_map(|index| snapshot.media.get(*index));
                    let labels: Vec<_> = media
                        .filter_map(|media| media.inline.as_ref()?.label.clone())
                        .collect();
                    HistoryAttachment {
                        id,
                        name: entry.name,
                        kind: entry.kind,
                        size: entry.size,
                        inline_image_labels: (!labels.is_empty()).then_some(labels),
                    }
                }
                Part::Context(context) => HistoryAttachment {
                    id,
                    name: context.label.clone(),
                    kind: HistoryAttachmentKind::Text,
                    size: context.text.len() as u64,
                    inline_image_labels: None,
                },
            });
        shown.collect()
    }

    /// The attachments and references for the message that takes the place of this one.
    pub(crate) async fn edited(
        &self,
        session_id: &str,
        text: &str,
        edit: MessageEditOptions,
        prepare: &PrepareAttachments,
    ) -> Result<(AttachmentSnapshot, Option<Vec<ContextReference>>)> {
        let (original, entries) = self.saved();
        let files = AttachmentSource::Files {
            paths: edit
                .attachments
                .iter()
                .flatten()
                .map(PathBuf::from)
                .collect(),
            text: text.to_owned(),
            images: edit.inline_images.unwrap_or_default(),
        };
        let Some(retained) = edit.retained_attachments else {
            let source = match edit.attachments {
                Some(_) => files,
                None => AttachmentSource::Saved(AttachmentSnapshot {
                    entries: Some(entries),
                    ..original
                }),
            };
            let snapshot = prepare(session_id.into(), source).await?;
            let contexts = edit.contexts.or_else(|| self.contexts.map(<[_]>::to_vec));
            return Ok((snapshot, contexts));
        };
        let parts = self.parts(entries);
        if retained
            .iter()
            .any(|id| !parts.iter().any(|saved| saved.id == *id))
        {
            return Err(Error::invalid("Unknown saved attachment for this message"));
        }
        let mut entries = Vec::new();
        let mut contexts = Vec::new();
        for Saved { id, part } in parts {
            match part {
                _ if !retained.contains(&id) => {}
                Part::Entry(entry) => entries.push(entry),
                Part::Context(context) => contexts.push(context.clone()),
            }
        }
        let saved = AttachmentSource::Saved(retain(&original, entries)?);
        let saved = prepare(session_id.into(), saved).await?;
        let added = prepare(session_id.into(), files).await?;
        contexts.extend(edit.contexts.unwrap_or_default());
        check_context_references(&contexts, "contexts")?;
        Ok((append(saved, added)?, Some(contexts)))
    }

    /// Everything that was saved, and what the window shows of it.
    fn saved(&self) -> (AttachmentSnapshot, Vec<AttachmentEntry>) {
        let mut snapshot = self
            .snapshot
            .cloned()
            .unwrap_or_else(|| AttachmentSnapshot {
                media: self.attachments.to_vec(),
                ..AttachmentSnapshot::default()
            });
        snapshot.media = distinct_image_labels(&snapshot.media);
        if let Some(entries) = snapshot.entries.clone() {
            return (snapshot, entries);
        }
        // shortcut: a message from before files had entries shows its files as one, split them when
        // the parts of such old messages have to be removed one by one.
        let mut entries = Vec::new();
        if !snapshot.media.is_empty() || !snapshot.blocks.is_empty() {
            entries.push(AttachmentEntry {
                name: "Saved attachments".into(),
                kind: HistoryAttachmentKind::File,
                size: snapshot.media.iter().map(|media| media.bytes).sum(),
                media_indexes: (0..snapshot.media.len()).collect(),
                block_indexes: (0..snapshot.blocks.len()).collect(),
            });
        }
        (snapshot, entries)
    }

    fn parts(&self, entries: Vec<AttachmentEntry>) -> Vec<Saved<'a>> {
        let sequence = self.sequence;
        let entries = entries.into_iter().enumerate().map(|(index, entry)| Saved {
            id: format!("saved_{sequence}_{index}"),
            part: Part::Entry(entry),
        });
        let contexts = self.contexts.unwrap_or_default().iter().enumerate();
        let contexts = contexts.map(|(index, context)| Saved {
            id: format!("context_{sequence}_{index}"),
            part: Part::Context(context),
        });
        entries.chain(contexts).collect()
    }
}

/// Only these entries, with their files and texts.
fn retain(from: &AttachmentSnapshot, entries: Vec<AttachmentEntry>) -> Result<AttachmentSnapshot> {
    let mut kept = AttachmentSnapshot::default();
    let mut retained = Vec::with_capacity(entries.len());
    let videos = from
        .entries
        .iter()
        .flatten()
        .filter(|entry| entry.kind == HistoryAttachmentKind::Video)
        .zip(from.recordings.iter().flatten())
        .collect::<Vec<_>>();
    for mut entry in entries {
        if let Some((_, recording)) = videos.iter().find(|(original, _)| **original == entry) {
            kept.recordings
                .get_or_insert_default()
                .push((*recording).clone());
        }
        for index in &mut entry.media_indexes {
            let media = from.media.get(*index);
            kept.media.push(
                media
                    .ok_or_else(|| Error::invalid("Missing saved media attachment"))?
                    .clone(),
            );
            *index = kept.media.len() - 1;
        }
        for index in &mut entry.block_indexes {
            let block = from.blocks.get(*index);
            kept.blocks.push(
                block
                    .ok_or_else(|| Error::invalid("Missing saved attachment contents"))?
                    .clone(),
            );
            *index = kept.blocks.len() - 1;
        }
        retained.push(entry);
    }
    kept.entries = Some(retained);
    Ok(kept)
}

fn append(saved: AttachmentSnapshot, added: AttachmentSnapshot) -> Result<AttachmentSnapshot> {
    let (media, blocks) = (saved.media.len(), saved.blocks.len());
    let mut entries = saved.entries.unwrap_or_default();
    entries.extend(
        added
            .entries
            .unwrap_or_default()
            .into_iter()
            .map(|mut entry| {
                entry
                    .media_indexes
                    .iter_mut()
                    .for_each(|index| *index += media);
                entry
                    .block_indexes
                    .iter_mut()
                    .for_each(|index| *index += blocks);
                entry
            }),
    );
    let mut all = AttachmentSnapshot {
        recordings: Some(
            [
                saved.recordings.unwrap_or_default(),
                added.recordings.unwrap_or_default(),
            ]
            .concat(),
        )
        .filter(|v| !v.is_empty()),
        media: distinct_image_labels(&[saved.media, added.media].concat()),
        blocks: [saved.blocks, added.blocks].concat(),
        entries: Some(entries),
    };
    all.validate("")?;
    Ok(all)
}
