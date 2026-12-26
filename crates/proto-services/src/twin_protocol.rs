//! The `twin.*` commands.

use fl_proto::{Issue, Validate, parsed};
use serde::{Deserialize, Serialize};

use crate::twin::{TwinConfigure, TwinForget, TwinReview, TwinTeach, TwinTrain, TwinUpdate};

/// One command; `requestId` comes back with the reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TwinCommand {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(flatten)]
    pub action: TwinAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TwinAction {
    #[serde(rename = "twin.get")]
    Get,
    #[serde(rename = "twin.scan")]
    Scan,
    #[serde(rename = "twin.cancel")]
    Cancel,
    #[serde(rename = "twin.train")]
    Train(TwinTrain),
    #[serde(rename = "twin.configure")]
    Configure(TwinConfigure),
    #[serde(rename = "twin.review")]
    Review(TwinReview),
    #[serde(rename = "twin.forget")]
    Forget(TwinForget),
    #[serde(rename = "twin.teach")]
    Teach(TwinTeach),
    #[serde(rename = "twin.update")]
    Update(TwinUpdate),
}

impl Validate for TwinCommand {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match &mut self.action {
            TwinAction::Get | TwinAction::Scan | TwinAction::Cancel => Ok(()),
            TwinAction::Train(input) => input.validate(path),
            TwinAction::Configure(input) => input.validate(path),
            TwinAction::Review(input) => input.validate(path),
            TwinAction::Forget(input) => input.validate(path),
            TwinAction::Teach(input) => input.validate(path),
            TwinAction::Update(input) => input.validate(path),
        }
    }
}

parsed!(TwinCommand);
