//! The `review.*` commands.

use fl_proto::{Issue, Validate, parsed};
use serde::{Deserialize, Serialize};

use crate::review::{ReviewRunRefInput, ReviewStartInput, ReviewSuggestInput, ReviewTriageInput};
use crate::review_run::ReviewDismissal;

/// One command; `requestId` comes back with the reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewCommand {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(flatten)]
    pub action: ReviewAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ReviewAction {
    #[serde(rename = "review.overview")]
    Overview,
    #[serde(rename = "review.suggest")]
    Suggest(ReviewSuggestInput),
    #[serde(rename = "review.start")]
    Start(ReviewStartInput),
    #[serde(rename = "review.get")]
    Get(ReviewRunRefInput),
    #[serde(rename = "review.stop")]
    Stop(ReviewRunRefInput),
    #[serde(rename = "review.list")]
    List,
    #[serde(rename = "review.triage")]
    Triage(ReviewTriageInput),
    #[serde(rename = "review.delete")]
    Delete(ReviewRunRefInput),
    #[serde(rename = "review.forget")]
    Forget(ReviewDismissal),
    #[serde(rename = "review.unsuggest")]
    Unsuggest,
}

impl Validate for ReviewCommand {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match &mut self.action {
            ReviewAction::Suggest(input) => input.validate(path),
            ReviewAction::Start(input) => input.validate(path),
            ReviewAction::Get(input) | ReviewAction::Stop(input) | ReviewAction::Delete(input) => {
                input.validate(path)
            }
            ReviewAction::Triage(input) => input.validate(path),
            ReviewAction::Forget(_)
            | ReviewAction::Overview
            | ReviewAction::List
            | ReviewAction::Unsuggest => Ok(()),
        }
    }
}

parsed!(ReviewCommand);
