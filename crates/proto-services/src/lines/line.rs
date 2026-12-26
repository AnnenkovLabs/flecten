//! A line and the settings shared by all of them.

use fl_proto::check::{join, len, opt_len, some};
use fl_proto::model_choice::ModelChoice;
use fl_proto::{Issue, Validate, parsed, str_enum};
use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::lines_line_id;

str_enum!(
    /// Which mascot pictures the line.
    #[derive(Default)]
    LinesShape {
        #[default] Circle = "circle", Square = "square", Hexagon = "hexagon", Diamond = "diamond",
        Triangle = "triangle", Ring = "ring", Star = "star", Ghost = "ghost",
    }
);
str_enum!(LinesTemplate { Github = "github" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesGithubRepo {
    pub triage: bool,
    pub triage_public: bool,
}

/// The chat model. Earlier files hold `provider/model`; one that does not split reads as none.
fn model<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<ModelChoice>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::String(id) => {
            let (provider, model) = id.split_once('/').unwrap_or((&id, ""));
            Ok(
                (!provider.is_empty() && !model.is_empty()).then(|| ModelChoice {
                    provider: provider.to_owned(),
                    model: model.to_owned(),
                    reasoning: None,
                    variant: None,
                }),
            )
        }
        value => ModelChoice::parse(value)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

fn patched_model<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<ModelChoice>>, D::Error> {
    model(deserializer).map(Some)
}

fn yes() -> bool {
    true
}

/// One line: its own role, scope, memory, threads, watches and models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesLine {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub shape: LinesShape,
    /// The person's own words on what this line is for.
    #[serde(default)]
    pub role: String,
    /// Project paths this line may see and work in; null means all.
    #[serde(default)]
    pub projects: Option<Vec<String>>,
    /// May speak first.
    #[serde(default = "yes")]
    pub initiative: bool,
    #[serde(default, deserialize_with = "model")]
    pub model: Option<ModelChoice>,
    #[serde(default)]
    pub scout_model: Option<String>,
    #[serde(default)]
    pub gate_model: Option<String>,
    #[serde(default)]
    pub fallback_model: Option<String>,
    /// Looks into stuck tasks in its projects.
    #[serde(default = "yes")]
    pub incidents: bool,
    /// Plugin channels (`<module>/<channel>`) bound to this line.
    #[serde(default)]
    pub channels: Vec<String>,
    /// Answers on GitHub for the repositories of its projects.
    #[serde(default)]
    pub github: bool,
    /// Per repository `owner/name`.
    #[serde(default)]
    pub github_repos: IndexMap<String, LinesGithubRepo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<LinesTemplate>,
    pub created_at: String,
}

/// What a person gives to create a line; all four are optional on the way in except the name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinesLineCreate {
    pub name: String,
    #[serde(default)]
    pub shape: LinesShape,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub projects: Option<Vec<String>>,
}

/// Only the fields to change; `Some(None)` sets null.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LinesLinePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<LinesShape>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub projects: Option<Option<Vec<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initiative: Option<bool>,
    #[serde(
        default,
        deserialize_with = "patched_model",
        skip_serializing_if = "Option::is_none"
    )]
    pub model: Option<Option<ModelChoice>>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub scout_model: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub gate_model: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub fallback_model: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incidents: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github_repos: Option<IndexMap<String, LinesGithubRepo>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesQuietHours {
    pub from: String,
    pub to: String,
}

/// Settings shared by every line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesSettings {
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Fixed quiet hours; null means learned from the rhythm.
    #[serde(default)]
    pub quiet_hours: Option<LinesQuietHours>,
    /// Fixed digest time; null means when they first show up after rest.
    #[serde(default)]
    pub digest_time: Option<String>,
    /// Lines sees what the person presses and opens. Off: nothing is collected.
    #[serde(default = "yes")]
    pub awareness: bool,
}

impl Default for LinesSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            quiet_hours: None,
            digest_time: None,
            awareness: true,
        }
    }
}

/// Only the settings to change; `Some(None)` sets null.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LinesSettingsPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub quiet_hours: Option<Option<LinesQuietHours>>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub digest_time: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awareness: Option<bool>,
}

impl Validate for LinesLine {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        lines_line_id(&self.id, path, "id")?;
        len(&self.name, 1, 40, path, "name")?;
        len(&self.role, 0, 2000, path, "role")?;
        self.model.validate(&join(path, "model"))
    }
}

impl Validate for LinesLineCreate {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.name, 1, 40, path, "name")?;
        len(&self.role, 0, 2000, path, "role")
    }
}

impl Validate for LinesLinePatch {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.name, 1, 40, path, "name")?;
        opt_len(&self.role, 0, 2000, path, "role")
    }
}

impl Validate for LinesSettings {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for LinesSettingsPatch {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

parsed!(
    LinesLine,
    LinesLineCreate,
    LinesLinePatch,
    LinesSettings,
    LinesSettingsPatch
);
