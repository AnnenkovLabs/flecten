//! Which session a command goes to.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, Turn};
use fl_events::{Command, RoutedCommand};
use fl_ports::CommandReply;
use fl_proto::actor::Actor;
use futures_util::future::{join_all, poll_immediate};
use serde_json::Value;

use super::Inner;
use super::hosted::Hosted;

const MENTIONS_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn history_changes() -> Error {
    Error::invalid("Conversation history is changing")
}

impl Inner {
    pub(super) fn refuse_editing(&self, session_id: Option<&str>) -> Result<()> {
        match session_id {
            Some(id) if self.lock().editing.contains(id) => Err(history_changes()),
            _ => Ok(()),
        }
    }

    /// Checks a command when it is sent. A run or a stop tells a recovery that the user is at work.
    pub(super) fn admit(&self, target: Option<&str>, command: &Command) -> Result<()> {
        self.refuse_editing(target)?;
        if let Some(id) = target
            && matches!(command, Command::Run(_) | Command::Stop { .. })
        {
            self.lock().touch(id);
        }
        Ok(())
    }

    /// `place` keeps the order of messages for the queue until the session has the command.
    pub(super) async fn dispatch(
        self: &Arc<Self>,
        command: RoutedCommand,
        target: Option<String>,
        place: Option<BoxFuture<'static, Result<Turn>>>,
    ) -> Result<CommandReply> {
        let place = match place {
            Some(place) => Some(place.await?),
            None => None,
        };
        let RoutedCommand {
            session_id,
            mut command,
        } = command;
        self.attach_mentions(&mut command).await?;
        if let Command::Run(mut run) = command {
            run.session_id = session_id;
            return self.run(*run, false).await;
        }
        if let (
            Command::Stop {
                worker_only: false, ..
            },
            Some(id),
        ) = (&command, &target)
        {
            self.summaries.cancel_pending(id);
        }
        if session_id.is_none() && command.is_waiter() {
            return self.answer_waiting(command).await;
        }
        let hosted = self.route(session_id.as_deref()).await?;
        self.refuse_editing(hosted.handle.session_id().as_deref())?;
        let stops = matches!(command, Command::Stop { .. });
        let mut reply = hosted.handle.send(command);
        let reply = match poll_immediate(&mut reply).await {
            Some(reply) => reply?,
            None => {
                drop(place);
                reply.await?
            }
        };
        if stops {
            hosted.handle.flush().await?;
        }
        if let Some(id) = hosted.handle.session_id() {
            self.lock().register(&id, &hosted);
        }
        Ok(reply)
    }

    /// Adds the files behind the links of a message to its attachments.
    async fn attach_mentions(&self, command: &mut Command) -> Result<()> {
        let Some(atlas) = &self.atlas else {
            return Ok(());
        };
        let (text, attachments) = match command {
            Command::Run(run)
                if !run.internal
                    && run.actor != Some(Actor::Twin)
                    && run.attachment_snapshot.is_none() =>
            {
                (&run.prompt, &mut run.attachments)
            }
            Command::QueueAdd(add)
                if add.actor != Some(Actor::Twin) && add.attachment_snapshot.is_none() =>
            {
                (&add.text, &mut add.attachments)
            }
            _ => return Ok(()),
        };
        let mentions = atlas
            .mentions(text, Abort::timeout(MENTIONS_TIMEOUT))
            .await?;
        if !mentions.is_empty() {
            let paths = mentions
                .iter()
                .map(|path| path.to_string_lossy().into_owned());
            attachments.get_or_insert_default().extend(paths);
        }
        Ok(())
    }

    /// An answer without a session goes to the task that waits for it.
    async fn answer_waiting(self: &Arc<Self>, command: Command) -> Result<CommandReply> {
        let (ids, with): (_, fn(Vec<String>) -> Command) = match command {
            Command::ApprovalAllowAll { ids } => (ids, |ids| Command::ApprovalAllowAll { ids }),
            Command::ApprovalDenyAll { ids } => (ids, |ids| Command::ApprovalDenyAll { ids }),
            Command::ApprovalRespond { ref id, .. }
            | Command::QuestionRespond { ref id, .. }
            | Command::QuestionDismiss { ref id, .. } => {
                let owner = self.owner_or_front(id).await?;
                return owner.handle.send(command).await;
            }
            command => return self.route(None).await?.handle.send(command).await,
        };
        let mut groups: Vec<(Arc<Hosted>, Vec<String>)> = Vec::new();
        for id in ids {
            let owner = self.owner_or_front(&id).await?;
            match groups
                .iter_mut()
                .find(|(known, _)| Arc::ptr_eq(known, &owner))
            {
                Some((_, ids)) => ids.push(id),
                None => groups.push((owner, vec![id])),
            }
        }
        let sent = groups
            .into_iter()
            .map(|(owner, ids)| owner.handle.send(with(ids)));
        let mut answers = Vec::new();
        for reply in join_all(sent).await {
            match reply?.into_json()? {
                Value::Array(part) => answers.extend(part),
                answer => answers.push(answer),
            }
        }
        Ok(CommandReply::Json(Value::Array(answers)))
    }

    /// The session whose tool call waits for the approval or question.
    pub(super) fn owner(&self, approval_id: &str) -> Option<Arc<Hosted>> {
        let open = self.registered().into_iter().map(|(_, hosted)| hosted);
        open.into_iter()
            .find(|hosted| hosted.handle.waits_for(approval_id))
    }

    async fn owner_or_front(self: &Arc<Self>, approval_id: &str) -> Result<Arc<Hosted>> {
        match self.owner(approval_id) {
            Some(owner) => Ok(owner),
            None => self.route(None).await,
        }
    }

    async fn route(self: &Arc<Self>, session_id: Option<&str>) -> Result<Arc<Hosted>> {
        if let Some(id) = session_id {
            return self.open(id).await;
        }
        if let Some(focused) = self.focused() {
            return Ok(focused);
        }
        let hosted = self.fresh(false).await?;
        self.lock().focus(&hosted);
        Ok(hosted)
    }
}
