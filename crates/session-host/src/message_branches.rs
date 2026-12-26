//! Editing a sent message and choosing between its versions. Both only add lines to the journal;
//! earlier messages and what followed them stay as they were.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, hash, task};
use fl_events::command::RunCommand;
use fl_events::context_reference::{ContextReference, check_context_references};
use fl_events::message_time::Surface;
use fl_events::storage::EventEnvelope;
use fl_events::{Event, EventKind, Issue, Validate};
use fl_ports::{AtlasAccess, HistoryHold, SessionLogs, SessionPool, TimedEvent};
use fl_proto::check::{count, join, strings};
use fl_proto::difficulty::Difficulty;
use fl_proto::inline_images::{InlineImage, MAX_INLINE_IMAGES};
use fl_proto::message_branches::MessageVersion;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_store::events::{BranchMessage, BranchProjection, project_branches};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::message_attachments::{PrepareAttachments, SentMessage};
use crate::storage::readable_events;

const MENTIONS_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_VOICE_SHARE: u8 = 100;

/// What goes with an edited message. Without `attachments` and `retained_attachments` it keeps
/// everything the message had.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MessageEditOptions {
    pub difficulty: Option<Difficulty>,
    /// Paths of new files.
    pub attachments: Option<Vec<String>>,
    pub contexts: Option<Vec<ContextReference>>,
    pub inline_images: Option<Vec<InlineImage>>,
    /// Ids of the saved attachments that stay.
    pub retained_attachments: Option<Vec<String>>,
    /// Share of the characters that came from voice input, 0 to 100.
    pub voice_share: Option<u8>,
    pub surface: Option<Surface>,
}

impl Validate for MessageEditOptions {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let attachments = self.attachments.as_deref().unwrap_or_default();
        strings(attachments, 100, 1, 4096, path, "attachments")?;
        let retained = self.retained_attachments.as_deref().unwrap_or_default();
        strings(retained, 130, 1, 256, path, "retainedAttachments")?;
        let contexts = self.contexts.as_deref().unwrap_or_default();
        check_context_references(contexts, &join(path, "contexts"))?;
        if self
            .voice_share
            .is_some_and(|share| share > MAX_VOICE_SHARE)
        {
            return Err(Issue::at(
                path,
                "voiceShare",
                "Expected a number from 0 to 100",
            ));
        }
        let images = self.inline_images.as_deref_mut().unwrap_or_default();
        count(images.len(), 0, MAX_INLINE_IMAGES, path, "inlineImages")?;
        images.iter_mut().try_for_each(|image| {
            image.adjacent = None;
            image.validate(&join(path, "inlineImages"))
        })
    }
}

/// A new text for a message of the user.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MessageEdit {
    pub message_id: String,
    pub text: String,
    pub reasoning: Option<ReasoningEffort>,
    pub options: MessageEditOptions,
}

/// The selected branch of a chat with the versions of its messages.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageHistory {
    pub events: Vec<TimedEvent>,
    pub message_versions: Vec<MessageVersion>,
}

/// Reads and changes the branches of chats.
#[derive(Clone)]
pub struct MessageBranches {
    pub pool: Arc<dyn SessionPool>,
    pub logs: Arc<dyn SessionLogs>,
    /// Finds the files behind the links of a message.
    pub atlas: Option<Arc<dyn AtlasAccess>>,
    pub prepare: PrepareAttachments,
}

/// How the run of the new message began.
type Start = Result<()>;

impl MessageBranches {
    /// The selected branch, with everything that happened until now.
    pub async fn read(&self, session_id: &str) -> Result<MessageHistory> {
        self.pool.flush(Some(session_id.into())).await?;
        view(self.logs.envelopes(session_id).await?)
    }

    /// Sends a message again with a new text, on a branch of its own. Resolves when its run began.
    pub fn edit(
        &self,
        session_id: String,
        mut edit: MessageEdit,
    ) -> BoxFuture<'static, Result<MessageHistory>> {
        let branches = self.clone();
        let work = async move {
            edit.options.validate("")?;
            let hold = branches.pool.hold_history(session_id.clone()).await?;
            branches.replace(&session_id, edit, &*hold).await
        };
        task::detached("message edit", Box::pin(work))
    }

    /// Shows another version of a message with everything that followed it.
    pub fn select(
        &self,
        session_id: String,
        message_id: String,
        variant_id: String,
    ) -> BoxFuture<'static, Result<MessageHistory>> {
        let branches = self.clone();
        let work = async move {
            let _hold = branches.pool.hold_history(session_id.clone()).await?;
            let projection = project_branches(&branches.logs.envelopes(&session_id).await?)?;
            visible(&projection, &message_id)?;
            let variants = projection.variants.get(&message_id).into_iter().flatten();
            let variant = { variants }.find(|known| known.variant_id == variant_id);
            let variant = variant.ok_or_else(|| Error::invalid("Unknown message variant"))?;
            let branch = projection
                .destinations
                .get(&variant_id)
                .unwrap_or(&variant.branch_id);
            branches.show(&session_id, branch).await?;
            branches.read(&session_id).await
        };
        task::detached("message version", Box::pin(work))
    }

    async fn replace(
        &self,
        session_id: &str,
        mut edit: MessageEdit,
        hold: &dyn HistoryHold,
    ) -> Result<MessageHistory> {
        let envelopes = self.logs.envelopes(session_id).await?;
        let projection = project_branches(&envelopes)?;
        let message = visible(&projection, &edit.message_id)?;
        let target = envelopes
            .iter()
            .find(|envelope| envelope.seq == message.sequence);
        let sent = target.and_then(|envelope| SentMessage::of(&envelope.event, message.sequence));
        let sent = sent.ok_or_else(|| Error::invalid("Only a user message can be edited"))?;
        self.attach_mentions(&sent, &mut edit).await?;
        // The same words sent again were dictated as much as before.
        let dictated = sent.voice_share.filter(|_| sent.text == edit.text);
        let voice_share = edit.options.voice_share.or(dictated);
        let surface = sent.surface.filter(|_| sent.text == edit.text);
        let surface = edit.options.surface.or(surface);
        let difficulty = edit.options.difficulty;
        let (snapshot, contexts) = sent
            .edited(session_id, &edit.text, edit.options, &self.prepare)
            .await?;
        let edited = EventKind::HistoryEdited {
            branch_id: format!("v_{}", hash::uuid()),
            parent_branch_id: projection.branch_id.clone(),
            message_id: edit.message_id,
            target_sequence: message.sequence,
        };
        self.logs.persist(Event::new(session_id, edited)).await?;
        let command = RunCommand {
            prompt: edit.text,
            session_id: Some(session_id.into()),
            attachment_snapshot: Some(snapshot),
            contexts,
            reasoning: edit.reasoning,
            difficulty,
            voice_share,
            surface,
            ..RunCommand::default()
        };
        if let Err(error) = self.start(session_id, command, hold).await {
            self.show(session_id, &projection.branch_id).await?;
            self.pool.close(session_id.into()).await?;
            return Err(error);
        }
        self.read(session_id).await
    }

    async fn attach_mentions(&self, sent: &SentMessage<'_>, edit: &mut MessageEdit) -> Result<()> {
        let Some(atlas) = &self.atlas else {
            return Ok(());
        };
        let mentions = atlas
            .mentions(&edit.text, Abort::timeout(MENTIONS_TIMEOUT))
            .await?;
        if mentions.is_empty() {
            return Ok(());
        }
        let options = &mut edit.options;
        if options.attachments.is_none() && options.retained_attachments.is_none() {
            let saved = sent.metadata().into_iter().map(|attachment| attachment.id);
            options.retained_attachments = Some(saved.collect());
        }
        let paths = mentions
            .iter()
            .map(|path| path.to_string_lossy().into_owned());
        options.attachments.get_or_insert_default().extend(paths);
        Ok(())
    }

    /// Resolves when the run began. It fails when an error comes first or the run ends without one.
    async fn start(&self, session_id: &str, command: RunCommand, hold: &dyn HistoryHold) -> Start {
        let (tell, begun) = oneshot::channel::<Start>();
        let tell = Arc::new(Mutex::new(Some(tell)));
        let first = move |outcome: Start| {
            if let Some(tell) = tell.lock().unwrap_or_else(PoisonError::into_inner).take() {
                let _ = tell.send(outcome);
            }
        };
        let (id, heard) = (session_id.to_owned(), first.clone());
        let _events = self
            .pool
            .subscribe(Arc::new(move |event| match &event.kind {
                _ if event.session_id != id => {}
                EventKind::SessionStarted(_) => heard(Ok(())),
                EventKind::Error(error) => heard(Err(Error::internal(error.message.clone()))),
                _ => {}
            }));
        let run = hold.run(command);
        task::spawn(
            "edited message",
            Box::pin(async move {
                let ended = run.await.map(|_| ());
                first(ended.and(Err(Error::internal(
                    "The edited message did not start a run",
                ))));
            }),
        );
        begun
            .await
            .unwrap_or_else(|_| Err(Error::internal("The edited message was not sent")))
    }

    async fn show(&self, session_id: &str, branch: &str) -> Result<()> {
        let branch_id = branch.to_owned();
        self.logs
            .persist(Event::new(
                session_id,
                EventKind::HistorySelected { branch_id },
            ))
            .await
    }
}

fn visible<'a>(projection: &'a BranchProjection, message_id: &str) -> Result<&'a BranchMessage> {
    let mut messages = projection.visible_messages.iter();
    messages
        .find(|message| message.message_id == message_id)
        .ok_or_else(|| Error::invalid("Message is no longer on the selected conversation branch"))
}

fn view(envelopes: Vec<EventEnvelope>) -> Result<MessageHistory> {
    let projection = project_branches(&envelopes)?;
    let mut message_versions = projection.message_versions.clone();
    for (version, message) in message_versions
        .iter_mut()
        .zip(&projection.visible_messages)
    {
        let sent = envelopes.binary_search_by_key(&message.sequence, |envelope| envelope.seq);
        let sent = sent
            .ok()
            .and_then(|index| SentMessage::of(&envelopes[index].event, message.sequence));
        if let Some(sent) = sent {
            version.attachments = Some(sent.metadata());
        }
    }
    let events = readable_events(projection.take_selected(envelopes));
    Ok(MessageHistory {
        events,
        message_versions,
    })
}
