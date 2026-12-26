//! The chats of this folder that are led from another computer, and the wake of a chat of this one
//! whose chats are elsewhere.

use std::sync::Arc;

use fl_base::hash::uuid;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::ToolResult;
use fl_events::command::RunCommand;
use fl_proto_services::chats::{
    ChatOperation, Code, LedChatNews, LedChatState, LedCommand, LedNews,
};

use super::code::{LandOrder, Landed, PackOrder};
use super::links::{ChatLink, ChatState};
use super::report::{sandbox_of, wake_message};
use super::service::{ChatService, Core};
use super::start::{Away, Leader, NewChat, start_chat};
use crate::started::start_run;

/// A refusal in `output`, the only text of a result that the leading computer reads.
fn refused(output: impl Into<String>) -> ToolResult {
    ToolResult {
        output: output.into(),
        ..ToolResult::default()
    }
}

impl ChatService {
    /// Runs an operation of a leader on another computer.
    pub async fn led(&self, command: LedCommand, signal: Abort) -> Result<ToolResult> {
        let chat = command
            .chat
            .clone()
            .or_else(|| command.args.id.clone())
            .unwrap_or_default();
        let core = Arc::clone(&self.0);
        let work = async move {
            let mut result = core.run_led(command, &signal).await?;
            if !result.ok
                && let Some(error) = &result.error
            {
                result.output.clone_from(error);
            }
            Ok(result)
        };
        self.0.in_order(&chat, Box::pin(work)).await
    }

    /// What the leader elsewhere would be woken with, and the state of each of its chats.
    pub async fn news(&self, leader: &str) -> Result<LedNews> {
        self.0.news(leader).await
    }

    /// The leader was woken with it; news that changed since stays undelivered.
    pub async fn heard(&self, leader: &str, chats: Vec<LedChatNews>) -> Result<()> {
        for LedChatNews { chat, news, .. } in chats {
            let questions = self.0.watch.questions(&chat);
            let leader = leader.to_owned();
            let heard = move |link: &mut ChatLink| {
                if link.leader == leader && link.news.as_ref() == Some(&news) {
                    link.heard(questions.into_iter().map(|question| question.id));
                }
            };
            self.0.links.update(&chat, Box::new(heard)).await?;
        }
        Ok(())
    }

    /// Wakes a chat here with news from elsewhere; false while it is busy.
    pub async fn wake(&self, chat: &str, prompt: String, news: String) -> Result<bool> {
        let (core, chat) = (Arc::clone(&self.0), chat.to_owned());
        let work = async move { core.wake(&chat, prompt, news).await };
        self.0
            .order
            .run("wake", "wake from elsewhere", Box::pin(work), &Abort::new())
            .await
    }

    /// Takes in the code a chat is to work on; its package is here already.
    pub async fn land(
        &self,
        code: Code,
        chat: &str,
        title: String,
        signal: Abort,
    ) -> Result<Landed> {
        let (core, own) = (Arc::clone(&self.0), chat.to_owned());
        let work = async move {
            core.check_trust()?;
            let dir = core.deps.code.package(&code.id)?;
            let order = LandOrder {
                cwd: core.deps.cwd.clone(),
                dir: dir.clone(),
                code,
                chat: own,
                title,
                sandboxes: core.deps.sandboxes(),
            };
            let landed = core.deps.code.land(order, signal).await;
            let _ = tokio::fs::remove_dir_all(dir).await;
            landed
        };
        self.0.in_order(chat, Box::pin(work)).await
    }

    /// The work of a finished chat as one commit on the code it started from.
    pub async fn pack(&self, leader: &str, chat: &str, id: String, signal: Abort) -> Result<Code> {
        let Core { deps, links, .. } = &*self.0;
        self.0.check_trust()?;
        let link = links.get(chat).await?;
        let link = link
            .filter(|link| link.away.is_some() && link.leader == leader)
            .ok_or_else(|| Error::invalid(format!("This chat does not lead {chat}.")))?;
        if link.state != ChatState::Finished || deps.pool.busy(chat) {
            let state = link.state.as_str();
            let error = format!("Only a finished chat can be applied. State: {state}.");
            return Err(Error::invalid(error));
        }
        let Some(sandbox) = sandbox_of(&deps.cwd, chat) else {
            let cwd = deps.cwd.display();
            return Err(Error::invalid(format!(
                "Chat {chat} has no sandbox: its work is already in {cwd} there."
            )));
        };
        let order = PackOrder {
            folder: sandbox.path.into(),
            dir: deps.code.package(&id)?,
            id,
            known: Vec::new(),
            base: Some(sandbox.base),
        };
        deps.code.pack(order, signal).await
    }
}

impl Core {
    /// Land, start and drop of one chat never overlap: a drop that follows a start waits for it.
    fn in_order<T: Send + 'static>(
        &self,
        chat: &str,
        work: BoxFuture<'static, Result<T>>,
    ) -> BoxFuture<'static, Result<T>> {
        self.order
            .run(&format!("led:{chat}"), "led chat", work, &Abort::new())
    }

    fn check_trust(&self) -> Result<()> {
        if (self.deps.trusted)() {
            return Ok(());
        }
        Err(Error::invalid(format!(
            "{} is not trusted on this computer. Trust it: open this folder in Flecten and accept the trust prompt.",
            self.deps.cwd.display()
        )))
    }

    async fn run_led(self: &Arc<Self>, command: LedCommand, signal: &Abort) -> Result<ToolResult> {
        use ChatOperation::{Answer, Apply, Computers, Send, Start, Stop};
        let (leader, args) = (&command.leader.id, &command.args);
        let (operation, id) = (args.operation, args.id.as_deref().unwrap_or_default());
        let elsewhere = args.computer.is_some() || args.folder.is_some();
        if elsewhere || matches!(operation, Computers | Apply) {
            return Ok(refused(
                "This is not something a chat does on another computer.",
            ));
        }
        if command.drop == Some(true) && !id.is_empty() {
            return self
                .remove(leader, id, command.unland.clone(), signal)
                .await;
        }
        let link = self.links.get(id).await?;
        // Deleted here meanwhile: there is nothing left to stop.
        if operation == Stop && link.is_none() {
            return Ok(ToolResult::ok(format!("There is no chat {id} to stop.")));
        }
        if matches!(operation, Start | Send | Answer) {
            self.check_trust()?;
        }
        if operation == Start {
            return self.start_led(command, signal).await;
        }
        if operation == Send && link.is_none_or(|link| link.leader != *leader) {
            return Ok(refused(
                "You can write only to chats you started on that computer.",
            ));
        }
        self.execute(leader, command.args.clone(), signal).await
    }

    async fn start_led(&self, command: LedCommand, signal: &Abort) -> Result<ToolResult> {
        let LedCommand {
            leader,
            args,
            access,
            chat,
            ..
        } = command;
        let (Some(access), Some(id), Some(title), Some(brief), Some(model)) =
            (access, chat, args.title, args.brief, args.model)
        else {
            return Ok(refused("start needs access, chat, title, brief and model."));
        };
        let landed = sandbox_of(&self.deps.cwd, &id).is_some();
        let away = Away {
            id: id.clone(),
            access,
            computer: leader.computer,
        };
        let leader = Leader {
            id: leader.id,
            title: leader.title,
        };
        let (reasoning, sandbox) = (args.reasoning, false);
        let chat = NewChat {
            title,
            brief,
            model: model.clone(),
            reasoning,
            sandbox,
        };
        let started =
            start_chat(&self.deps, &self.links, &leader, chat, signal, Some(away)).await?;
        let place = match started.sandbox {
            None => "It works in the folder itself, which has no commit to cut a sandbox from."
                .to_owned(),
            Some(own) if landed => {
                format!("It works in its own sandbox on branch {}.", own.branch)
            }
            Some(own) => format!(
                "It works in its own sandbox on branch {}, cut from the last commit of that folder.",
                own.branch
            ),
        };
        Ok(ToolResult::ok(format!(
            "Started chat {id} on {model}. {place}"
        )))
    }

    /// Removes a chat with all that was made for it.
    async fn remove(
        &self,
        leader: &str,
        chat: &str,
        unland: Option<String>,
        signal: &Abort,
    ) -> Result<ToolResult> {
        let Self { deps, links, .. } = self;
        let foreign = || Ok(refused(format!("This chat does not lead {chat}.")));
        // Only what was made for this leader goes: a link to it, or a sandbox no chat ran in yet.
        match links.get(chat).await? {
            Some(link) if link.leader != leader => return foreign(),
            Some(link) => self.watch.stop(vec![link]).await?,
            None if !deps.logs.read(chat).await?.is_empty() => return foreign(),
            None => {}
        }
        deps.pool.close(chat.to_owned()).await?;
        deps.logs.close(chat).await?;
        let _ = deps.logs.delete(chat).await;
        if let Some(sandbox) = sandbox_of(&deps.cwd, chat) {
            deps.sandboxes().remove(&sandbox.id, true).await?;
        }
        links.forget(chat).await?;
        // A folder made for this chat is emptied only while no other chat lives in it.
        if let Some(work) = unland
            && links.list().await?.is_empty()
            && self.summaries(None).await?.is_empty()
        {
            deps.code
                .unland(deps.cwd.clone(), work, signal.clone())
                .await?;
        }
        Ok(ToolResult::ok(format!("Removed chat {chat}.")))
    }

    /// The chats led by `leader` from another computer.
    async fn led_by(&self, leader: &str) -> Result<Vec<ChatLink>> {
        let mut links = self.links.list().await?;
        links.retain(|link| link.away.is_some() && link.leader == leader);
        Ok(links)
    }

    async fn news(&self, leader: &str) -> Result<LedNews> {
        let untold = |link: &ChatLink| !link.delivered && link.state != ChatState::Working;
        for link in self.led_by(leader).await? {
            if untold(&link) && link.news.is_none() {
                let news = |link: &mut ChatLink| link.news = Some(uuid());
                self.links.update(&link.chat, Box::new(news)).await?;
            }
        }
        let all = self.led_by(leader).await?;
        let due = all
            .iter()
            .filter(|link| untold(link) && link.news.is_some());
        let due: Vec<ChatLink> = due.cloned().collect();
        let working = all.iter().filter(|link| link.state == ChatState::Working);
        let working: Vec<ChatLink> = working.cloned().collect();
        let prompt = if due.is_empty() {
            None
        } else {
            let reported = self.watch.reported(due.clone()).await?;
            let config = (self.deps.config)();
            Some(wake_message(&self.deps.cwd, &config, &reported, &working).await)
        };
        let news = |link: ChatLink| LedChatNews {
            chat: link.chat,
            state: link.state.as_str().to_owned(),
            news: link.news.unwrap_or_default(),
        };
        let state = |link: ChatLink| LedChatState {
            sandbox: sandbox_of(&self.deps.cwd, &link.chat).is_some(),
            state: link.state.as_str().to_owned(),
            chat: link.chat,
        };
        Ok(LedNews {
            prompt,
            chats: due.into_iter().map(news).collect(),
            states: all.into_iter().map(state).collect(),
        })
    }

    async fn wake(&self, chat: &str, prompt: String, news: String) -> Result<bool> {
        // A deleted leader has nobody to wake.
        if self.links.woken(&news).await? || self.deps.logs.read(chat).await?.is_empty() {
            return Ok(true);
        }
        if self.deps.pool.busy(chat) {
            return Ok(false);
        }
        let run = RunCommand {
            prompt,
            internal: true,
            ..RunCommand::default()
        };
        if start_run(Arc::clone(&self.deps.pool), chat, run)
            .await
            .is_err()
        {
            return Ok(false);
        }
        self.links.note_woken(news).await?;
        Ok(true)
    }
}
