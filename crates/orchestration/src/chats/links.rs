//! Who leads whom, in `.flecten/chats.json`.

use std::path::Path;

use fl_base::paths::project_paths;
use fl_base::{BoxFuture, Error, Result};
use fl_proto::str_enum;
use fl_proto_services::chats::LedAccess;
use serde::{Deserialize, Serialize};

use crate::json_file::JsonFile;

str_enum!(
    /// What a led chat does, as its leader hears it.
    ChatState {
        Working = "working", Asking = "asking", Finished = "finished", Failed = "failed",
        Stopped = "stopped", Interrupted = "interrupted",
    }
);

impl ChatState {
    /// The chat is not done with what it was asked.
    pub(crate) fn is_open(self) -> bool {
        matches!(self, Self::Working | Self::Asking)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AwayLeader {
    pub(crate) computer: String,
}

/// A led chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChatLink {
    pub(crate) chat: String,
    pub(crate) leader: String,
    pub(crate) title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sandbox_id: Option<String>,
    /// False when the leader only wrote to a chat that already existed.
    pub(crate) started: bool,
    pub(crate) state: ChatState,
    pub(crate) delivered: bool,
    /// Questions the leader has already heard about.
    pub(crate) question_ids: Vec<String>,
    /// Set when the leader lives on another computer: it asks for news, nothing wakes it here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) away: Option<AwayLeader>,
    /// What the leader may do there; the chat never gets more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) access: Option<LedAccess>,
    /// Id of the news a leader elsewhere was offered; gone with the next change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) news: Option<String>,
    /// When the user stopped the chat; its leader may not start it again without them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) stopped_at: Option<i64>,
}

impl ChatLink {
    /// A chat that begins to work for `leader`.
    pub(crate) fn new(chat: &str, leader: &str, title: &str) -> Self {
        Self {
            chat: chat.to_owned(),
            leader: leader.to_owned(),
            title: title.to_owned(),
            model: None,
            sandbox_id: None,
            started: false,
            state: ChatState::Working,
            delivered: false,
            question_ids: Vec::new(),
            away: None,
            access: None,
            news: None,
            stopped_at: None,
        }
    }

    /// A state that the leader has to hear of.
    pub(crate) fn turn(&mut self, state: ChatState) {
        self.state = state;
        self.delivered = false;
        self.news = None;
        self.stopped_at = None;
    }

    /// The leader heard of the chat and of these questions.
    pub(crate) fn heard(&mut self, questions: impl IntoIterator<Item = String>) {
        self.delivered = true;
        for id in questions {
            if !self.question_ids.contains(&id) {
                self.question_ids.push(id);
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Stored {
    links: Vec<ChatLink>,
    /// Ids of the news that already woke a chat here, so none runs twice.
    #[serde(default)]
    woken: Vec<String>,
}

const WOKEN: usize = 50;

/// Edits take their place in the queue when they are asked for and happen even if nobody waits.
pub(crate) struct ChatLinks(JsonFile<Stored>);

impl ChatLinks {
    pub(crate) fn new(cwd: &Path) -> Self {
        let path = project_paths(cwd).flecten.join("chats.json");
        Self(JsonFile::new(path, |value| {
            let stored: Stored = fl_base::json::from_value(value)?;
            let named = |link: &ChatLink| !link.chat.is_empty() && !link.leader.is_empty();
            if !stored.links.iter().all(named) {
                return Err(Error::invalid("A led chat needs an id and a leader."));
            }
            Ok(stored)
        }))
    }

    pub(crate) async fn list(&self) -> Result<Vec<ChatLink>> {
        Ok(self.0.read().await?.links)
    }

    pub(crate) async fn get(&self, chat: &str) -> Result<Option<ChatLink>> {
        Ok(self
            .list()
            .await?
            .into_iter()
            .find(|link| link.chat == chat))
    }

    pub(crate) async fn woken(&self, id: &str) -> Result<bool> {
        Ok(self.0.read().await?.woken.iter().any(|known| known == id))
    }

    fn change(&self, edit: Box<dyn FnOnce(&mut Stored) + Send>) -> BoxFuture<'static, Result<()>> {
        let written = self.0.change(Box::new(move |mut stored| {
            edit(&mut stored);
            Ok(stored)
        }));
        Box::pin(async move { written.await.map(drop) })
    }

    pub(crate) fn note_woken(&self, id: String) -> BoxFuture<'static, Result<()>> {
        self.change(Box::new(move |stored| {
            stored.woken.push(id);
            let old = stored.woken.len().saturating_sub(WOKEN);
            stored.woken.drain(..old);
        }))
    }

    /// Adds a link as the newest; it takes the place of an earlier one of the chat.
    pub(crate) fn put(&self, link: ChatLink) -> BoxFuture<'static, Result<()>> {
        self.change(Box::new(move |stored| {
            stored.links.retain(|known| known.chat != link.chat);
            stored.links.push(link);
        }))
    }

    /// Edits the link of a chat; one that is not led stays so.
    pub(crate) fn update(
        &self,
        chat: &str,
        edit: Box<dyn FnOnce(&mut ChatLink) + Send>,
    ) -> BoxFuture<'static, Result<()>> {
        let chat = chat.to_owned();
        self.change(Box::new(move |stored| {
            if let Some(link) = stored.links.iter_mut().find(|link| link.chat == chat) {
                edit(link);
            }
        }))
    }

    /// A deleted chat neither leads nor is led.
    pub(crate) fn forget(&self, chat: &str) -> BoxFuture<'static, Result<()>> {
        let chat = chat.to_owned();
        self.change(Box::new(move |stored| {
            stored
                .links
                .retain(|link| link.chat != chat && link.leader != chat);
        }))
    }

    pub(crate) fn settled(&self) -> BoxFuture<'static, ()> {
        self.0.settled()
    }
}
