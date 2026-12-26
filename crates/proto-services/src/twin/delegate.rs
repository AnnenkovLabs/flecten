//! What Twin is asked to judge and what it decides.

use fl_proto::check::{count, ensure, join, len, opt_len, strings};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use super::{TwinArea, TwinEmotion, TwinUsage, check_twin_areas};

str_enum!(TwinPhase { Prepare = "prepare", Checkpoint = "checkpoint", Final = "final", Question = "question" });
str_enum!(TwinVerdict { Pass = "pass", Revise = "revise", AskUser = "ask_user" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TwinDelegateInput {
    pub phase: TwinPhase,
    pub user_messages: Vec<String>,
    pub task: String,
    pub directive: String,
    /// The reply exactly as it stands in the chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// Chat whose trajectory Twin follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// Start of the stretch Twin has not looked at yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub areas: Option<Vec<TwinArea>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TwinDecision {
    pub verdict: TwinVerdict,
    pub voice: String,
    pub instructions: String,
    pub entry_ids: Vec<String>,
    pub emotion: TwinEmotion,
    #[serde(default)]
    pub areas: Vec<TwinArea>,
    /// How many more steps of work to let pass before looking again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look_again_after: Option<u32>,
    pub usage: TwinUsage,
    pub provider: String,
    pub model: String,
}

/// One stretch of work with the user's words about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TwinEpisode {
    pub session_id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preceding_assistant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

impl Validate for TwinDelegateInput {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        strings(&self.user_messages, 16, 0, 16_000, path, "userMessages")?;
        len(&self.task, 0, 16_000, path, "task")?;
        len(&self.directive, 0, 16_000, path, "directive")?;
        opt_len(&self.result, 0, 24_000, path, "result")?;
        opt_len(&self.chat_id, 1, 256, path, "chatId")?;
        opt_len(&self.since, 0, 64, path, "since")?;
        let areas = join(path, "areas");
        self.areas
            .as_mut()
            .map_or(Ok(()), |list| check_twin_areas(list, &areas, ""))
    }
}

impl Validate for TwinDecision {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.voice, 0, 3000, path, "voice")?;
        len(&self.instructions, 0, 6000, path, "instructions")?;
        count(self.entry_ids.len(), 0, 8, path, "entryIds")?;
        self.entry_ids
            .iter()
            .try_for_each(|id| len(id, 1, 256, path, "entryIds"))?;
        check_twin_areas(&mut self.areas, &join(path, "areas"), "")?;
        let again = self.look_again_after.is_none_or(|n| (1..=60).contains(&n));
        ensure(
            again,
            path,
            "lookAgainAfter",
            "Expected a number from 1 to 60",
        )?;
        self.usage.validate(&join(path, "usage"))
    }
}

impl Validate for TwinEpisode {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.session_id, 1, 256, path, "sessionId")?;
        len(&self.text, 1, 16_000, path, "text")?;
        opt_len(&self.before, 0, 4000, path, "before")?;
        opt_len(&self.after, 0, 4000, path, "after")?;
        opt_len(
            &self.preceding_assistant,
            0,
            16_000,
            path,
            "precedingAssistant",
        )?;
        opt_len(&self.reference, 1, 1024, path, "reference")
    }
}

parsed!(TwinDelegateInput, TwinDecision, TwinEpisode);
