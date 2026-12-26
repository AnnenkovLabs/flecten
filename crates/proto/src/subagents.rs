//! Subagents, their results and the chat between them.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::{ensure, join, js_trim, len, number, opt_len, opt_number, some};
use crate::{Issue, Validate, parsed};

const NAMES: [&str; 6] = ["Milo", "Lumi", "Pip", "Kiki", "Nori", "Bobo"];

/// Name and avatar of the subagent at `index`.
pub fn subagent_identity(index: usize) -> (String, usize) {
    let avatar = index % NAMES.len();
    let name = match index / NAMES.len() {
        0 => NAMES[avatar].to_owned(),
        cycle => format!("{} {}", NAMES[avatar], cycle + 1),
    };
    (name, avatar)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentInfo {
    pub id: String,
    pub call_id: String,
    pub name: String,
    pub avatar: u8,
    pub agent: String,
    pub prompt: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentUsage {
    #[serde(serialize_with = "number")]
    pub input: f64,
    #[serde(serialize_with = "number")]
    pub output: f64,
    #[serde(serialize_with = "number")]
    pub cached: f64,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
    pub cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
    pub reasoning: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
    pub cache_write: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubagentResult {
    pub ok: bool,
    pub summary: String,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub usage: SubagentUsage,
}

/// The `subagent.*` events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SubagentEnvelope<T = Value> {
    #[serde(rename = "subagent.started", rename_all = "camelCase")]
    Started {
        session_id: String,
        subagent: SubagentInfo,
    },
    #[serde(rename = "subagent.event", rename_all = "camelCase")]
    Event {
        session_id: String,
        id: String,
        event: T,
    },
    #[serde(rename = "subagent.finished", rename_all = "camelCase")]
    Finished {
        session_id: String,
        id: String,
        result: SubagentResult,
        cancelled: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Participant {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ChatTarget {
    Team {},
    Direct { ids: [String; 2] },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ChatPost {
    pub target: ChatTarget,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    pub id: String,
    pub from: Participant,
    pub to: Participant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_to: Option<Participant>,
    pub sent_at: i64,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
}

/// The two sides of a dialogue, `None` for a team message. A user can join without changing them.
pub fn dialogue(message: &AgentMessage) -> Option<[&Participant; 2]> {
    if message.to.id == "team" {
        return None;
    }
    Some(match &message.also_to {
        Some(other) => [&message.to, other],
        None => [&message.from, &message.to],
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SubagentUpdate {
    Message { message: Box<AgentMessage> },
    Peers { allowed: bool },
    Pause { paused: bool },
    Delete,
}

impl Validate for SubagentInfo {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        len(&self.call_id, 1, usize::MAX, path, "callId")?;
        len(&self.name, 1, usize::MAX, path, "name")?;
        ensure(
            self.avatar <= 5,
            path,
            "avatar",
            "Too big: expected at most 5",
        )?;
        len(&self.agent, 1, usize::MAX, path, "agent")
    }
}

impl Validate for Participant {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        len(&self.name, 1, usize::MAX, path, "name")
    }
}

impl Validate for ChatTarget {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            ChatTarget::Team {} => Ok(()),
            ChatTarget::Direct { ids } => ids
                .iter()
                .try_for_each(|id| len(id, 1, usize::MAX, path, "ids")),
        }
    }
}

impl Validate for ChatPost {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.target.validate(&join(path, "target"))?;
        len(&self.text, 1, 4000, path, "text")?;
        ensure(
            !js_trim(&self.text).is_empty(),
            path,
            "text",
            "Invalid input",
        )?;
        opt_len(&self.reply_to, 1, usize::MAX, path, "replyTo")
    }
}

impl Validate for AgentMessage {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        self.from.validate(&join(path, "from"))?;
        self.to.validate(&join(path, "to"))?;
        self.also_to.validate(&join(path, "alsoTo"))?;
        let time = (0..=8_640_000_000_000_000).contains(&self.sent_at);
        ensure(time, path, "sentAt", "Invalid time")?;
        len(&self.text, 1, 4000, path, "text")
    }
}

impl Validate for SubagentUpdate {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            SubagentUpdate::Message { message } => message.validate(&join(path, "message")),
            _ => Ok(()),
        }
    }
}

parsed!(
    SubagentInfo,
    ChatTarget,
    ChatPost,
    AgentMessage,
    SubagentUpdate
);
