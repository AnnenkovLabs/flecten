//! What a leading chat does with a chat: it writes to it, answers it and brings its work in.

use std::sync::Arc;

use fl_base::Result;
use fl_base::time::parse_iso;
use fl_events::{Command, RoutedCommand, ToolResult};
use fl_exec::sandbox::SandboxApply;
use fl_proto::actor::Actor;
use fl_proto_services::chats::ChatsArgs;

use super::deps::fail;
use super::links::{ChatLink, ChatState};
use super::report::sandbox_of;
use super::service::{Core, done};
use super::start::origin_context;
use crate::peers::{last_user_message, stopped};
use crate::started::hand_over;

impl Core {
    pub(super) async fn send(&self, leader: &str, id: &str, message: String) -> Result<ToolResult> {
        let (title, link, summary) = self.existing(id).await?;
        let all = self.links.list().await?;
        if id == leader {
            return Ok(fail("A chat cannot write to itself."));
        }
        if all
            .iter()
            .any(|entry| entry.chat == leader && entry.leader == id)
        {
            return Ok(fail(
                "That chat leads this one. Your last message is your report to it.",
            ));
        }
        if link.as_ref().is_some_and(|link| link.leader != leader) {
            return Ok(fail(format!("Another chat leads {id}.")));
        }
        if all.iter().any(|entry| entry.leader == id) {
            return Ok(fail(format!("Chat {id} leads chats of its own.")));
        }
        // A led chat knows when the user stopped it; any other one says so in its own record.
        let stopped_at = match &link {
            Some(link) => link.stopped_at,
            None => summary
                .filter(stopped)
                .and_then(|chat| parse_iso(&chat.updated_at)),
        };
        if let Some(at) = stopped_at {
            let journal = self.watch.read(leader).await?;
            // A leader on another computer keeps its journal there, so nothing is known of it.
            if !journal.is_empty() && last_user_message(&journal) <= at {
                return Ok(fail(
                    "The user stopped that chat. Only they can let it work again: ask them first.",
                ));
            }
        }
        let mut next = link
            .clone()
            .unwrap_or_else(|| ChatLink::new(id, leader, &title));
        next.title.clone_from(&title);
        (next.state, next.delivered) = (ChatState::Working, false);
        next.stopped_at = None;
        let started = next.started;
        self.links.put(next).await?;
        // A chat the leader did not start has not been told who writes to it.
        let contexts = match started {
            true => None,
            false => Some(vec![origin_context(leader, &self.title_of(leader).await?)]),
        };
        let busy = self.deps.pool.busy(id);
        let pool = Arc::clone(&self.deps.pool);
        if let Err(error) = hand_over(pool, leader, id, message, contexts, busy).await {
            match link {
                Some(link) => self.links.put(link).await?,
                None => self.links.forget(id).await?,
            }
            return Err(error);
        }
        let output = match busy {
            true => format!("The working chat {id} reads it at its next step."),
            false => format!("Chat {id} started again."),
        };
        Ok(done(
            output,
            id,
            &title,
            link.as_ref().and_then(|link| link.model.as_deref()),
        ))
    }
    pub(super) async fn answer(
        &self,
        leader: &str,
        id: &str,
        args: &ChatsArgs,
    ) -> Result<ToolResult> {
        let link = self.led(leader, id).await?;
        let question = args.question_id.clone().unwrap_or_default();
        if !self
            .watch
            .questions(id)
            .iter()
            .any(|pending| pending.id == question)
        {
            return Ok(fail(format!("Chat {id} has no open question {question}.")));
        }
        let command = Command::QuestionRespond {
            id: question.clone(),
            answers: args.answers.clone().unwrap_or_default(),
            note: Some("Answered by the agent of the leading chat, not by the user.".to_owned()),
            actor: Some(Actor::Agent),
            orchestrator: Some(leader.to_owned()),
        };
        self.deps
            .pool
            .send(RoutedCommand {
                session_id: Some(id.to_owned()),
                command,
            })
            .await?;
        let answered = question.clone();
        let noted = move |link: &mut ChatLink| {
            if !link.question_ids.contains(&answered) {
                link.question_ids.push(answered);
            }
        };
        self.links.update(id, Box::new(noted)).await?;
        Ok(done(
            format!("Answered {question}."),
            id,
            &link.title,
            link.model.as_deref(),
        ))
    }

    pub(super) async fn apply(&self, leader: &str, id: &str) -> Result<ToolResult> {
        let link = self.led(leader, id).await?;
        if link.state != ChatState::Finished || self.deps.pool.busy(id) {
            let state = link.state.as_str();
            return Ok(fail(format!(
                "Only a finished chat can be applied. State: {state}."
            )));
        }
        let cwd = &self.deps.cwd;
        let Some(sandbox) = sandbox_of(cwd, id) else {
            let error =
                format!("Chat {id} has no sandbox: its work is already in the project folder.");
            return Ok(fail(error));
        };
        let branch = &sandbox.branch;
        if sandbox_of(cwd, leader).is_some() {
            return Ok(fail(format!(
                "You work in your own worktree. Commit the work of that chat and merge branch {branch} there."
            )));
        }
        let files = match self.deps.sandboxes().apply(&sandbox.id).await? {
            SandboxApply::Applied { files } => files,
            SandboxApply::NoChanges => return Ok(fail("The sandbox holds no changes.")),
            SandboxApply::Conflict { detail } => {
                return Ok(fail(format!(
                    "The changes conflict with the project, nothing was applied. {detail}"
                )));
            }
        };
        self.deps.files_changed();
        let output = format!(
            "Applied {files} file(s) of branch {branch} to the project as uncommitted changes."
        );
        Ok(done(output, id, &link.title, link.model.as_deref()))
    }
}
