//! What the person asks of Twin.

use fl_proto::check::{count, ensure, join, len, opt_len, some};
use fl_proto::model_choice::ModelChoice;
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use super::{TwinReaction, TwinSourceId, lesson, strength};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinTrain {
    pub source_ids: Vec<TwinSourceId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub training_model: Option<ModelChoice>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinConfigure {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_ids: Option<Vec<TwinSourceId>>,
    /// `Some(None)` goes back to the default model.
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub training_model: Option<Option<ModelChoice>>,
}

str_enum!(TwinReviewVerdict { Accept = "accept", Reject = "reject" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinReviewEdits {
    pub summary: String,
    pub content: String,
    pub applies_when: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reaction: Option<TwinReaction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinReview {
    pub candidate_id: String,
    pub action: TwinReviewVerdict,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edits: Option<TwinReviewEdits>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinForget {
    pub id: String,
    pub expected_revision: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinTeach {
    pub summary: String,
    pub content: String,
    pub applies_when: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reaction: Option<TwinReaction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TwinEdits {
    pub summary: String,
    pub content: String,
    pub applies_when: String,
    pub reaction: TwinReaction,
    pub strength: u8,
    pub voice: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinUpdate {
    pub id: String,
    pub expected_revision: u64,
    pub edits: TwinEdits,
}

impl Validate for TwinTrain {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.source_ids.len(), 1, 12, path, "sourceIds")?;
        self.training_model.validate(&join(path, "trainingModel"))
    }
}

impl Validate for TwinConfigure {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let ids = self.source_ids.as_ref().map_or(0, Vec::len);
        count(ids, 0, 12, path, "sourceIds")?;
        if let Some(model) = &mut self.training_model {
            model.validate(&join(path, "trainingModel"))?;
        }
        Ok(())
    }
}

impl Validate for TwinReview {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.candidate_id, 1, 100, path, "candidateId")?;
        let Some(edits) = &self.edits else {
            return Ok(());
        };
        let at = join(path, "edits");
        lesson(&edits.summary, &edits.content, &edits.applies_when, &at)?;
        edits
            .strength
            .map_or(Ok(()), |value| strength(value, &at))?;
        opt_len(&edits.voice, 1, 600, &at, "voice")
    }
}

fn revision(id: &str, expected: u64, path: &str) -> Result<(), Issue> {
    len(id, 1, 256, path, "id")?;
    ensure(
        expected >= 1,
        path,
        "expectedRevision",
        "Expected a positive number",
    )
}

impl Validate for TwinForget {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        revision(&self.id, self.expected_revision, path)
    }
}

impl Validate for TwinTeach {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        lesson(&self.summary, &self.content, &self.applies_when, path)?;
        opt_len(&self.path, 1, 1024, path, "path")?;
        opt_len(&self.before, 0, 2000, path, "before")?;
        opt_len(&self.after, 0, 2000, path, "after")?;
        self.strength
            .map_or(Ok(()), |value| strength(value, path))?;
        opt_len(&self.voice, 0, 600, path, "voice")
    }
}

impl Validate for TwinUpdate {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        revision(&self.id, self.expected_revision, path)?;
        let at = join(path, "edits");
        let edits = &self.edits;
        lesson(&edits.summary, &edits.content, &edits.applies_when, &at)?;
        strength(edits.strength, &at)?;
        len(&edits.voice, 0, 600, &at, "voice")
    }
}

parsed!(
    TwinTrain,
    TwinConfigure,
    TwinReview,
    TwinForget,
    TwinTeach,
    TwinUpdate
);
