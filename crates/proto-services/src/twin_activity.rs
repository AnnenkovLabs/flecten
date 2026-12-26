//! The dialogue of the user's representative with the worker.

use fl_proto::check::{count, join, len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use crate::twin::{TwinEmotion, TwinPhase, TwinUsage};

str_enum!(TwinActivityState {
    Running = "running", Pass = "pass", Revise = "revise", AskUser = "ask_user",
    Error = "error", Cancelled = "cancelled", Exhausted = "exhausted", Disabled = "disabled",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinActivity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub phase: TwinPhase,
    pub state: TwinActivityState,
    pub emotion: TwinEmotion,
    pub voice: String,
    pub instructions: String,
    pub entry_ids: Vec<String>,
    pub corrections: u32,
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<TwinUsage>,
}

/// `twin.activity`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TwinActivityEvent {
    #[serde(rename = "twin.activity", rename_all = "camelCase")]
    Activity {
        session_id: String,
        activity: TwinActivity,
    },
}

impl Validate for TwinActivity {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.voice, 0, 4000, path, "voice")?;
        len(&self.instructions, 0, 8000, path, "instructions")?;
        count(self.entry_ids.len(), 0, 32, path, "entryIds")?;
        self.usage.validate(&join(path, "usage"))
    }
}

parsed!(TwinActivity);
