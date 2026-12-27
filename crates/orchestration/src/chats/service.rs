//! The `chats` tool: the operations of a leading chat, and the wake that follows them.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result, task};
use fl_events::ToolResult;
use fl_events::storage::{SessionListOptions, SessionSummary};
use fl_ports::LedChats;
use fl_proto_services::chats::{ChatComputer, ChatOperation, ChatResult, ChatsArgs};

use super::deps::{ChatDeps, fail};
use super::links::{ChatLink, ChatLinks};
use super::start::{Leader, NewChat, start_chat};
use super::watch::ChatWatch;

/// The chats of a project that lead others or are led, also across computers.
#[derive(Clone)]
pub struct ChatService(pub(super) Arc<Core>);

pub(super) struct Core {
    pub(super) deps: Arc<ChatDeps>,
    pub(super) links: Arc<ChatLinks>,
    pub(super) watch: Arc<ChatWatch>,
    /// What must not overlap for one led chat, and the wakes from elsewhere.
    pub(super) order: KeyedSerializer,
}

/// The fields an operation cannot do without that are absent.
fn missing(args: &ChatsArgs) -> Vec<&'static str> {
    let id = ("id", args.id.is_some());
    let needed = match args.operation {
        ChatOperation::Start => vec![
            ("title", args.title.is_some()),
            ("brief", args.brief.is_some()),
            ("model", args.model.is_some()),
        ],
        ChatOperation::Send => vec![id, ("message", args.message.is_some())],
        ChatOperation::Answer => vec![
            id,
            ("questionId", args.question_id.is_some()),
            ("answers", args.answers.is_some()),
        ],
        ChatOperation::Read | ChatOperation::Stop | ChatOperation::Apply => vec![id],
        ChatOperation::Models | ChatOperation::List | ChatOperation::Computers => Vec::new(),
    };
    needed
        .into_iter()
        .filter(|(_, given)| !given)
        .map(|(name, _)| name)
        .collect()
}

/// A result about one chat; the window opens the chat from it.
pub(super) fn done(output: String, chat: &str, title: &str, model: Option<&str>) -> ToolResult {
    about(output, chat, title, model, None)
}

/// `done` for a chat on another computer, with its folder there.
pub(super) fn about(
    output: String,
    chat: &str,
    title: &str,
    model: Option<&str>,
    place: Option<(ChatComputer, String)>,
) -> ToolResult {
    let (computer, cwd) = place.unzip();
    let data = ChatResult::Chat {
        session_id: chat.to_owned(),
        title: title.to_owned(),
        model: model.map(str::to_owned),
        computer,
        cwd,
    };
    ToolResult {
        data: serde_json::to_value(data).ok(),
        ..ToolResult::ok(output)
    }
}

impl ChatService {
    /// Follows the chats of the pool from now on.
    pub fn new(deps: ChatDeps) -> Self {
        let links = Arc::new(ChatLinks::new(&deps.cwd));
        let deps = Arc::new(deps);
        let watch = ChatWatch::new(Arc::clone(&deps), Arc::clone(&links));
        Self(Arc::new(Core {
            deps,
            links,
            watch,
            order: KeyedSerializer::new(),
        }))
    }

    /// The user stopped the leading chat: its chats stop and do not wake it.
    pub async fn stop_led(&self, leader: &str) -> Result<()> {
        let Core { links, watch, .. } = &*self.0;
        let mut own = links.list().await?;
        own.retain(|link| link.leader == leader && link.started);
        watch.stop(own).await?;
        for link in links
            .list()
            .await?
            .iter()
            .filter(|link| link.leader == leader)
        {
            links
                .update(&link.chat, Box::new(|link| link.delivered = true))
                .await?;
        }
        self.0.stop_away(leader).await
    }

    /// After a restart: the chats that were working are interrupted. Their leaders hear of it when
    /// `allowed` says that runs may go on by themselves.
    pub async fn recover(&self, allowed: bool) -> Result<()> {
        self.0.watch.recover(allowed).await
    }

    /// A deleted chat neither leads nor is led.
    pub async fn forget(&self, chat: &str) -> Result<()> {
        self.0.watch.forget(chat).await?;
        // Chats elsewhere go on: only their link to the deleted leader is dropped.
        let _ = self.0.forget_away(chat).await;
        Ok(())
    }

    /// Stops following the pool and waits until the file is written.
    pub async fn dispose(&self) {
        self.0.watch.dispose().await;
    }
}

impl LedChats for ChatService {
    fn execute(
        &self,
        leader: &str,
        args: ChatsArgs,
        signal: Abort,
    ) -> BoxFuture<'static, ToolResult> {
        let (core, leader) = (Arc::clone(&self.0), leader.to_owned());
        // A start that nobody waits for any more still takes back what it made.
        let work = async move { core.execute(&leader, args, &signal).await };
        let work = task::detached("chats", Box::pin(work));
        Box::pin(async move { work.await.unwrap_or_else(|error| fail(error.message)) })
    }
}

impl Core {
    pub(super) async fn summaries(&self, query: Option<String>) -> Result<Vec<SessionSummary>> {
        self.deps
            .logs
            .list(SessionListOptions {
                query,
                ..Default::default()
            })
            .await
    }

    pub(super) async fn title_of(&self, id: &str) -> Result<String> {
        let known = self
            .summaries(None)
            .await?
            .into_iter()
            .find(|entry| entry.id == id);
        Ok(known.map_or_else(|| id.to_owned(), |entry| entry.title))
    }

    pub(super) async fn existing(
        &self,
        id: &str,
    ) -> Result<(String, Option<ChatLink>, Option<SessionSummary>)> {
        let link = self.links.get(id).await?;
        let summary = self
            .summaries(None)
            .await?
            .into_iter()
            .find(|entry| entry.id == id);
        let title = summary
            .as_ref()
            .map(|entry| entry.title.clone())
            .or_else(|| Some(link.as_ref()?.title.clone()));
        match title {
            Some(title) => Ok((title, link, summary)),
            None => Err(Error::invalid(format!(
                "There is no chat {id}. Use list to find one."
            ))),
        }
    }

    pub(super) async fn led(&self, leader: &str, id: &str) -> Result<ChatLink> {
        let link = self
            .links
            .get(id)
            .await?
            .filter(|link| link.leader == leader);
        link.ok_or_else(|| Error::invalid(format!("This chat does not lead {id}.")))
    }

    /// Whether the chat is one of this folder.
    pub(super) async fn is_local(&self, id: &str) -> Result<bool> {
        Ok(self.links.get(id).await?.is_some() || !self.deps.logs.read(id).await?.is_empty())
    }

    /// Runs one operation for the chat `leader`.
    pub(super) async fn execute(
        self: &Arc<Self>,
        leader: &str,
        args: ChatsArgs,
        signal: &Abort,
    ) -> Result<ToolResult> {
        let operation = args.operation;
        let missing = missing(&args);
        if !missing.is_empty() {
            return Ok(fail(format!(
                "{} needs {}.",
                operation.as_str(),
                missing.join(", ")
            )));
        }
        let mine = self.links.get(leader).await?;
        let from_away = mine.as_ref().is_some_and(|link| link.away.is_some());
        if from_away && (args.computer.is_some() || operation == ChatOperation::Computers) {
            let error = "A chat led from another computer stays on the computer it runs on.";
            return Ok(fail(error));
        }
        let reads = matches!(
            operation,
            ChatOperation::Models
                | ChatOperation::List
                | ChatOperation::Read
                | ChatOperation::Computers
        );
        if !reads && mine.is_some_and(|link| link.started) {
            return Ok(fail(
                "A chat that another chat started leads no chats of its own.",
            ));
        }
        if !from_away && let Some(result) = self.elsewhere(leader, &args, signal).await? {
            return Ok(result);
        }
        let id = args.id.as_deref().unwrap_or_default();
        match operation {
            // Always answered above: only the computers of the daemon know it.
            ChatOperation::Computers => Ok(fail("computers needs the Flecten daemon.")),
            ChatOperation::Models => Ok(self.models(args.query.as_deref())),
            ChatOperation::List => {
                let mut here = self.list(args.query).await?;
                if !from_away {
                    here.output += &self.away_section(signal).await?;
                }
                Ok(here)
            }
            ChatOperation::Read => self.read(leader, id).await,
            ChatOperation::Send => {
                self.send(leader, id, args.message.clone().unwrap_or_default())
                    .await
            }
            ChatOperation::Apply => self.apply(leader, id).await,
            ChatOperation::Start => self.start(leader, args, signal).await,
            ChatOperation::Answer => self.answer(leader, id, &args).await,
            ChatOperation::Stop => {
                let link = self.led(leader, id).await?;
                self.watch.stop(vec![link.clone()]).await?;
                Ok(done(
                    format!("Stopped chat {id}."),
                    id,
                    &link.title,
                    link.model.as_deref(),
                ))
            }
        }
    }

    async fn start(&self, leader: &str, args: ChatsArgs, signal: &Abort) -> Result<ToolResult> {
        let leader = Leader {
            id: leader.to_owned(),
            title: self.title_of(leader).await?,
        };
        let (title, model) = (
            args.title.unwrap_or_default(),
            args.model.unwrap_or_default(),
        );
        let chat = NewChat {
            title: title.clone(),
            brief: args.brief.unwrap_or_default(),
            model: model.clone(),
            reasoning: args.reasoning,
            sandbox: args.sandbox == Some(true),
        };
        let started = start_chat(&self.deps, &self.links, &leader, chat, signal, None).await?;
        let place = match (&started.sandbox, &started.from_leader) {
            (Some(sandbox), Some(own)) => format!(
                "It works in its own sandbox on branch {}, cut from your branch {}: your uncommitted changes are not there.",
                sandbox.branch, own.branch
            ),
            (Some(sandbox), None) => {
                format!("It works in its own sandbox on branch {}.", sandbox.branch)
            }
            (None, _) => "It works in the same folder as you.".to_owned(),
        };
        let id = &started.id;
        let output = format!(
            "Started chat {id} on {model}. {place} Flecten wakes you when it finishes or asks."
        );
        Ok(done(output, id, &title, Some(&model)))
    }
}
