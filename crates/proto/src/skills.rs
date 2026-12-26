//! Skills added to a conversation and the cards that describe them.

use serde::{Deserialize, Serialize};

use crate::check::{count, join, len, number, opt_len, opt_number, opt_trimmed, strings, trimmed};
use crate::model_choice::ModelChoice;
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(SkillTrust { Trusted = "trusted", Untrusted = "untrusted" });

/// A skill whose verbatim text the harness added to the conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillReference {
    pub name: String,
    pub revision: String,
    pub directory: String,
    pub resources: Vec<String>,
    pub trust: SkillTrust,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Checks the references of one message, at most 200.
pub fn check_skill_references(
    references: &mut Vec<SkillReference>,
    path: &str,
) -> Result<(), Issue> {
    count(references.len(), 0, 200, path, "")?;
    references.validate(path)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillNeighbour {
    pub skill: String,
    pub difference: String,
}

/// Metadata about a skill. It never replaces or paraphrases the skill's own text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCard {
    pub situations: Vec<String>,
    pub changes: String,
    pub not_for: Vec<String>,
    pub closest: Vec<SkillNeighbour>,
    /// One short line the agent sees in place of the description; older cards have none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
}

str_enum!(SkillCardsState { Idle = "idle", Writing = "writing", Cancelled = "cancelled", Error = "error" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadySkillCard {
    pub name: String,
    pub card: SkillCard,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillCardsProgress {
    pub total: u64,
    pub done: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillCardFailure {
    pub name: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCardsUsage {
    #[serde(serialize_with = "number")]
    pub input: f64,
    #[serde(serialize_with = "number")]
    pub output: f64,
    #[serde(serialize_with = "number")]
    pub cached: f64,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillCardsSnapshot {
    /// Whether background selection is on.
    pub enabled: bool,
    pub state: SkillCardsState,
    /// Skills whose current text has a complete card.
    pub ready: Vec<ReadySkillCard>,
    /// Installed, trusted skills without a complete card for their current text.
    pub missing: Vec<String>,
    /// Progress of the current or last writing job.
    pub progress: SkillCardsProgress,
    pub failed: Vec<SkillCardFailure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelChoice>,
    pub usage: SkillCardsUsage,
}

impl Validate for SkillReference {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.name, 1, 256, path, "name")?;
        len(&self.revision, 1, 128, path, "revision")?;
        len(&self.directory, 0, 4096, path, "directory")?;
        strings(&self.resources, 1000, 0, 4096, path, "resources")?;
        opt_len(&self.version, 0, 64, path, "version")
    }
}

impl Validate for SkillCard {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.situations.len(), 1, 16, path, "situations")?;
        for text in &mut self.situations {
            trimmed(text, 1, 500, path, "situations")?;
        }
        trimmed(&mut self.changes, 1, 1000, path, "changes")?;
        count(self.not_for.len(), 0, 12, path, "notFor")?;
        for text in &mut self.not_for {
            trimmed(text, 1, 500, path, "notFor")?;
        }
        count(self.closest.len(), 0, 6, path, "closest")?;
        for near in &mut self.closest {
            trimmed(&mut near.skill, 1, 256, path, "closest.skill")?;
            trimmed(&mut near.difference, 1, 700, path, "closest.difference")?;
        }
        opt_trimmed(&mut self.when, 1, 160, path, "when")
    }
}

impl Validate for SkillCardsSnapshot {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        for ready in &mut self.ready {
            ready.card.validate(&join(path, "ready"))?;
        }
        self.model.validate(&join(path, "model"))
    }
}

parsed!(SkillReference, SkillCard, SkillCardsSnapshot);
