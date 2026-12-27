//! The stored record formats of each producer. Unknown keys are ignored.

use fl_proto::actor::{Actor, is_human};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
pub(crate) struct Block {
    #[serde(rename = "type")]
    pub kind: String,
    pub text: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Content {
    Text(String),
    Blocks(Vec<Block>),
}

#[derive(Deserialize)]
pub(crate) struct Message {
    pub role: String,
    pub content: Content,
    pub synthetic: Option<bool>,
    pub ignored: Option<bool>,
    pub internal: Option<bool>,
}

impl Message {
    /// Written by the program in the name of a role.
    pub fn machine(&self) -> bool {
        self.synthetic == Some(true) || self.ignored == Some(true) || self.internal == Some(true)
    }
}

/// The record of Claude Code, Oh My Pi and Command Code.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Chat {
    #[serde(rename = "type")]
    pub kind: String,
    pub message: Message,
    pub is_meta: Option<bool>,
    pub is_sidechain: Option<bool>,
    pub is_automated: Option<bool>,
    pub is_summary: Option<bool>,
    pub agent_id: Option<String>,
    pub user_type: Option<String>,
    pub is_compact_summary: Option<bool>,
    pub is_visible_in_transcript_only: Option<bool>,
    /// Who made the record, as `{"kind": "human"}` in newer versions of Claude Code.
    pub origin: Option<Value>,
    #[serde(rename = "sourceToolAssistantUUID")]
    pub source_tool_assistant_uuid: Option<String>,
    pub synthetic: Option<bool>,
    pub meta: Option<ChatMeta>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChatMeta {
    pub source: Option<String>,
    pub is_automated: Option<bool>,
    pub is_meta: Option<bool>,
    pub is_summary: Option<bool>,
}

pub(crate) fn filled(value: &Option<String>) -> bool {
    value.as_deref().is_some_and(|value| !value.is_empty())
}

pub(crate) fn read<'a, T: Deserialize<'a>>(value: &'a Value) -> Option<T> {
    T::deserialize(value).ok()
}

#[derive(Deserialize)]
pub(crate) struct Codex {
    #[serde(rename = "type")]
    pub kind: String,
    pub payload: CodexMessage,
}

#[derive(Deserialize)]
pub(crate) struct CodexMessage {
    #[serde(rename = "type")]
    pub kind: String,
    pub role: String,
    pub content: Vec<Block>,
    pub internal_chat_message_metadata_passthrough: Option<CodexMetadata>,
}

#[derive(Deserialize)]
pub(crate) struct CodexMetadata {
    pub content_item_kinds: Option<Vec<String>>,
    pub content_item_metadata: Option<Vec<CodexItem>>,
}

#[derive(Deserialize)]
pub(crate) struct CodexItem {
    pub provenance: Option<Provenance>,
}

#[derive(Deserialize)]
pub(crate) struct Provenance {
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Deserialize)]
struct CodexSession {
    #[serde(rename = "type")]
    kind: String,
    payload: CodexSessionMeta,
}

#[derive(Deserialize)]
struct CodexSessionMeta {
    #[serde(default)]
    source: Value,
    thread_source: Option<String>,
    parent_thread_id: Option<String>,
    forked_from_id: Option<String>,
    agent_role: Option<String>,
    subagent_history_start_ordinal: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PiHeader {
    #[serde(rename = "type")]
    kind: String,
    parent_session: Option<String>,
    #[serde(default)]
    subagent: Value,
    internal: Option<bool>,
}

pub(crate) fn codex_subagent(value: &Value) -> bool {
    let Some(record) = read::<CodexSession>(value).filter(|r| r.kind == "session_meta") else {
        return false;
    };
    let meta = record.payload;
    meta.thread_source.as_deref() == Some("subagent")
        || filled(&meta.parent_thread_id)
        || filled(&meta.forked_from_id)
        || filled(&meta.agent_role)
        || meta.subagent_history_start_ordinal.is_some()
        || match &meta.source {
            Value::Object(source) => source.contains_key("subagent"),
            Value::String(source) => source.contains("\"subagent\""),
            _ => false,
        }
}

pub(crate) fn pi_subagent(value: &Value) -> bool {
    let Some(header) = read::<PiHeader>(value).filter(|h| h.kind == "session") else {
        return false;
    };
    let subagent = match &header.subagent {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64() != Some(0.0),
        Value::String(value) => !value.is_empty(),
        _ => true,
    };
    filled(&header.parent_session) || subagent || header.internal == Some(true)
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum OwnEvent {
    #[serde(rename = "session.started")]
    Started {
        prompt: String,
        internal: Option<bool>,
        resumed: Option<bool>,
        continuation: Option<bool>,
        role: Option<String>,
        actor: Option<String>,
        origin: Option<Value>,
    },
    #[serde(rename = "steer.applied")]
    Steer { text: String, actor: Option<String> },
}

fn human(actor: Option<String>) -> bool {
    is_human(actor.and_then(|name| fl_base::json::from_value::<Actor>(name.into()).ok()))
}

/// The words of the person in one event of this product, bare or in its log envelope.
pub(crate) fn own_words(value: &Value) -> Option<String> {
    let event = read::<OwnEvent>(&value["event"]).or_else(|| read::<OwnEvent>(value))?;
    match event {
        OwnEvent::Steer { text, actor } => human(actor).then_some(text),
        OwnEvent::Started {
            prompt,
            internal,
            resumed,
            continuation,
            role,
            actor,
            origin,
        } => {
            // A task of a line is written by its agent.
            let started_by_program = internal == Some(true)
                || origin.as_ref().and_then(Value::as_str) == Some("lines")
                || resumed == Some(true)
                || continuation == Some(true)
                || role.as_deref() == Some("worker");
            (!started_by_program && human(actor)).then_some(prompt)
        }
    }
}
