//! The model a chat uses.

use serde::{Deserialize, Serialize};

use crate::check::{len, opt_len};
use crate::reasoning_effort::ReasoningEffort;
use crate::{Issue, Validate, parsed};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoice {
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

/// Payload of `model.selected`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelected {
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    pub session_id: String,
}

impl ModelSelected {
    pub fn new(session_id: String, choice: ModelChoice) -> ModelSelected {
        let ModelChoice {
            provider,
            model,
            reasoning,
            variant,
        } = choice;
        ModelSelected {
            provider,
            model,
            reasoning,
            variant,
            session_id,
        }
    }
}

impl Validate for ModelChoice {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.provider, 1, usize::MAX, path, "provider")?;
        len(&self.model, 1, usize::MAX, path, "model")?;
        opt_len(&self.variant, 1, usize::MAX, path, "variant")
    }
}

impl Validate for ModelSelected {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.provider, 1, usize::MAX, path, "provider")?;
        len(&self.model, 1, usize::MAX, path, "model")?;
        opt_len(&self.variant, 1, usize::MAX, path, "variant")?;
        len(&self.session_id, 1, usize::MAX, path, "sessionId")
    }
}

parsed!(ModelChoice, ModelSelected);
