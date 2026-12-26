//! The `chats` tool: chats that lead other chats, also on other computers.

use fl_proto::access_mode::Policy;
use fl_proto::check::{count, join, len, opt_len, opt_trimmed};
use fl_proto::question::QuestionAnswer;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use crate::formats::commit;
use crate::moves::{MoveFile, move_id};

/// Set on a chat another chat started: who runs it and which model it was given.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartedBy {
    pub chat: String,
    pub model: String,
}

str_enum!(ChatOperation {
    Models = "models", Start = "start", List = "list", Read = "read", Send = "send",
    Answer = "answer", Stop = "stop", Apply = "apply", Computers = "computers",
});

/// Arguments of the `chats` tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ChatsArgs {
    pub operation: ChatOperation,
    /// Chat id from start or list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Name of the chat in the sidebar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The whole task, for a reader who saw none of this chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// Exact provider/model address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    /// Give the chat its own git worktree and branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<QuestionAnswer>>,
    /// Filters models or list by text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Another computer, by the name `computers` prints.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
    /// `start` on another computer: a folder of its list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatComputer {
    pub id: String,
    pub name: String,
}

/// `data` of a `chats` result about one chat; the window opens the chat from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ChatResult {
    #[serde(rename = "chat", rename_all = "camelCase")]
    Chat {
        session_id: String,
        title: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Set for a chat on another computer; `cwd` is its folder there.
        #[serde(skip_serializing_if = "Option::is_none")]
        computer: Option<ChatComputer>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedPermissions {
    pub read: Policy,
    pub write: Policy,
    pub shell: Policy,
    pub network: Policy,
    pub mcp: Policy,
    pub skill: Policy,
    pub external_path: Policy,
    pub destructive: Policy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedSandbox {
    pub enabled: bool,
    pub allow_network: bool,
}

/// What the leading chat may do on its computer: a chat it leads elsewhere gets no more.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedAccess {
    pub permissions: LedPermissions,
    pub sandbox: LedSandbox,
}

/// A git bundle with code only: `work` is the commit that holds a folder as it was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Code {
    pub id: String,
    pub file: MoveFile,
    pub work: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedLeader {
    pub id: String,
    pub title: String,
    pub computer: String,
}

/// `chats.led`: the `chats` tool of a chat on another computer, run on this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedCommand {
    pub leader: LedLeader,
    pub args: ChatsArgs,
    /// Needed to start a chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<LedAccess>,
    /// The id the started chat gets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// With `stop`: the chat and its sandbox are removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop: Option<bool>,
    /// With `drop`: what landed in a folder made for the chat, to be taken out of it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unland: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedChatNews {
    pub chat: String,
    pub state: String,
    pub news: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedChatState {
    pub chat: String,
    pub state: String,
    pub sandbox: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedNews {
    /// What the leading chat is woken with; null when there is nothing new.
    #[serde(deserialize_with = "Option::deserialize")]
    pub prompt: Option<String>,
    /// The states the prompt covers; `chats.led.heard` marks exactly these as delivered.
    pub chats: Vec<LedChatNews>,
    /// Every chat of the leader there; `sandbox` says whether its sandbox still exists.
    pub states: Vec<LedChatState>,
}

fn chat_id(id: &str, path: &str, key: &str) -> Result<(), Issue> {
    len(id, 1, 200, path, key)
}

impl Validate for StartedBy {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.chat, 1, usize::MAX, path, "chat")?;
        len(&self.model, 1, usize::MAX, path, "model")
    }
}

impl Validate for ChatsArgs {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.id, 1, usize::MAX, path, "id")?;
        opt_trimmed(&mut self.title, 1, 72, path, "title")?;
        opt_trimmed(&mut self.brief, 1, usize::MAX, path, "brief")?;
        opt_len(&self.model, 1, usize::MAX, path, "model")?;
        opt_trimmed(&mut self.message, 1, usize::MAX, path, "message")?;
        opt_len(&self.question_id, 1, usize::MAX, path, "questionId")?;
        if let Some(answers) = &mut self.answers {
            count(answers.len(), 1, 6, path, "answers")?;
            answers.validate(&join(path, "answers"))?;
        }
        opt_trimmed(&mut self.query, 1, 200, path, "query")?;
        opt_trimmed(&mut self.computer, 1, 80, path, "computer")?;
        opt_len(&self.folder, 1, 4096, path, "folder")
    }
}

impl Validate for ChatResult {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for LedAccess {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for Code {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        move_id(&self.id, path, "id")?;
        self.file.validate(&join(path, "file"))?;
        commit(&self.work, path, "work")
    }
}

impl Validate for LedCommand {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let leader = join(path, "leader");
        chat_id(&self.leader.id, &leader, "id")?;
        len(&self.leader.title, 0, 200, &leader, "title")?;
        len(&self.leader.computer, 1, 80, &leader, "computer")?;
        self.args.validate(&join(path, "args"))?;
        if let Some(chat) = &self.chat {
            chat_id(chat, path, "chat")?;
        }
        self.unland
            .as_deref()
            .map_or(Ok(()), |unland| commit(unland, path, "unland"))
    }
}

impl Validate for LedNews {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let ids = self
            .chats
            .iter()
            .map(|chat| &chat.chat)
            .chain(self.states.iter().map(|s| &s.chat));
        ids.into_iter().try_for_each(|id| chat_id(id, path, "chat"))
    }
}

parsed!(
    StartedBy, ChatsArgs, ChatResult, LedAccess, Code, LedCommand, LedNews
);
