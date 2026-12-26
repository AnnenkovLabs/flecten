//! Sessions as the journal and its index know them.

use fl_proto::str_enum;
use fl_proto_services::chats::StartedBy;
use fl_proto_services::moves::{MoveMarkState, MovePeer};
use serde::{Deserialize, Serialize};

use crate::event::{Event, TitleSource};
use crate::run_result::RunStopReason;

str_enum!(AttentionAcceptance { Accepted = "accepted", Stopped = "stopped" });

/// What the journal says about unfinished work, kept in the index so it is not read for this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionAttention {
    /// An approval or a question is open.
    pub waiting: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acceptance: Option<AttentionAcceptance>,
}

/// Where a chat moved or came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovedChat {
    pub state: MoveMarkState,
    pub peer: MovePeer,
}

/// One chat in the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_title: Option<bool>,
    pub project: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<RunStopReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interrupted: Option<bool>,
    pub message_count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    pub last_prompt: String,
    /// The chat that started this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_by: Option<StartedBy>,
    /// Absent in summaries written before the field existed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attention: Option<SessionAttention>,
    /// Read from the session folder at listing; absent for a chat that never moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved: Option<MovedChat>,
}

/// Which chats to list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionListOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
}

/// How much of a chat its copy keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ForkSessionOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u64>,
    /// Keep the conversation through the reply to this user message, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// One line of a journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventEnvelope {
    pub seq: u64,
    pub ts: String,
    pub schema_version: u32,
    pub session_id: String,
    pub event: Event,
}

/// Journal and index backend. Media, checkpoints and queue files remain workspace-owned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum StorageRequest {
    Append {
        event: Box<Event>,
    },
    Read {
        session_id: String,
    },
    List {
        options: SessionListOptions,
    },
    Rename {
        session_id: String,
        title: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<TitleSource>,
    },
    Delete {
        session_id: String,
    },
    Fork {
        session_id: String,
        options: ForkSessionOptions,
    },
}
