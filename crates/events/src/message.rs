//! The history of a chat as it goes to a model.

use std::sync::Arc;

use fl_proto::check::some;
use fl_proto::difficulty::Difficulty;
use fl_proto::inline_images::InlineImage;
use fl_proto::modules::ModuleReference;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::skills::SkillReference;
use fl_proto::str_enum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::attachment::AttachmentReference;
use crate::context_summary::ContextSummary;
use crate::memory_command::MemoryReference;
use crate::shared;
use crate::tool::ToolCall;

str_enum!(
    /// The level a message was sent with; `Auto` means no level was sent.
    SentEffort {
        None = "none", Minimal = "minimal", Low = "low", Medium = "medium", High = "high",
        Xhigh = "xhigh", Max = "max", Auto = "auto",
    }
);

impl From<Option<ReasoningEffort>> for SentEffort {
    fn from(effort: Option<ReasoningEffort>) -> Self {
        match effort {
            None => SentEffort::Auto,
            Some(ReasoningEffort::None) => SentEffort::None,
            Some(ReasoningEffort::Minimal) => SentEffort::Minimal,
            Some(ReasoningEffort::Low) => SentEffort::Low,
            Some(ReasoningEffort::Medium) => SentEffort::Medium,
            Some(ReasoningEffort::High) => SentEffort::High,
            Some(ReasoningEffort::Xhigh) => SentEffort::Xhigh,
            Some(ReasoningEffort::Max) => SentEffort::Max,
        }
    }
}

str_enum!(
    /// Language a translated chat works in.
    WorkingLanguage { English = "en" }
);

/// An image, document or recording with its bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePart {
    pub media_type: String,
    /// The chip in the text that stands for this image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline: Option<InlineImage>,
    /// Local source or durable artifact, never sent as an image URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The bytes in Base64.
    #[serde(with = "shared")]
    pub data: Arc<str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_tokens: Option<u64>,
}

/// A turn of the human or of the harness.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_language: Option<WorkingLanguage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_language: Option<String>,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_summary: Option<Box<ContextSummary>>,
    /// Exact human input, distinct from hooks, translations and memory context.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_source: Option<String>,
    /// Harness-injected notice, memory block or loop continuation, not a human turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub synthetic: bool,
    /// When it reached the model, in epoch milliseconds; `content` says the same in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<i64>,
    /// Difficulty in force from this message on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    /// Reasoning level in force when the message was sent; absent in older sessions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<SentEffort>,
    /// Per-turn injected context (e.g. dictionary) excluded from prompt cache breakpoints.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ephemeral: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_references: Option<Vec<MemoryReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_references: Option<Vec<ModuleReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_references: Option<Vec<SkillReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<ImagePart>>,
    /// Replay resolves these artifact references before sending history to a provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recordings: Option<Vec<Recording>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_refs: Option<Vec<AttachmentReference>>,
}

/// A turn of the model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_language: Option<WorkingLanguage>,
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    /// Opaque provider data needed to continue the same conversation.
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub provider_data: Option<Value>,
}

/// The answer to one tool call.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_facts: Option<MediaFacts>,
    pub tool_call_id: String,
    pub name: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// Waiting tools this result loaded; `content` describes them for protocols without references.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loaded_tools: Option<Vec<String>>,
    /// What goes with the tool references where the protocol shows the loaded tools itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_references: Option<Vec<MemoryReference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_references: Option<Vec<ModuleReference>>,
}

/// One entry of a history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Message {
    User(Box<UserMessage>),
    Assistant(AssistantMessage),
    Tool(ToolMessage),
}

impl Message {
    /// A user turn with nothing but text.
    pub fn user(content: String) -> Self {
        UserMessage {
            content,
            ..UserMessage::default()
        }
        .into()
    }

    pub fn as_user(&self) -> Option<&UserMessage> {
        match self {
            Message::User(message) => Some(message),
            _ => None,
        }
    }

    pub fn as_assistant(&self) -> Option<&AssistantMessage> {
        match self {
            Message::Assistant(message) => Some(message),
            _ => None,
        }
    }

    pub fn as_tool(&self) -> Option<&ToolMessage> {
        match self {
            Message::Tool(message) => Some(message),
            _ => None,
        }
    }

    /// The text of the turn.
    pub fn content(&self) -> &str {
        match self {
            Message::User(message) => &message.content,
            Message::Assistant(message) => &message.content,
            Message::Tool(message) => &message.content,
        }
    }
}

impl From<UserMessage> for Message {
    fn from(message: UserMessage) -> Self {
        Message::User(Box::new(message))
    }
}

impl From<AssistantMessage> for Message {
    fn from(message: AssistantMessage) -> Self {
        Message::Assistant(message)
    }
}

impl From<ToolMessage> for Message {
    fn from(message: ToolMessage) -> Self {
        Message::Tool(message)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub path: String,
    pub media_type: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFacts {
    pub duration_seconds: f64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub source_fps: Option<f64>,
    pub has_audio: bool,
}
