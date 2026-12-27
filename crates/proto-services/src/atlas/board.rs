//! Boards: `boards/<slug>/board.json` plus one `boards/<slug>/cards/<id>.md` per card.

use fl_proto::check::{count, join, len, opt_len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{AtlasAuthor, AtlasSpace, atlas_path, icon};

str_enum!(
    #[derive(Default)]
    AtlasColumnRole {
        Backlog = "backlog", Active = "active", Review = "review", Done = "done",
        #[default] Custom = "custom",
    }
);
str_enum!(
    #[derive(Default)]
    AtlasPriority { Low = "low", #[default] Normal = "normal", High = "high" }
);
str_enum!(AtlasPullState { Open = "open", Merged = "merged", Closed = "closed" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasColumn {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub role: AtlasColumnRole,
}

/// The contents of `board.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasBoardMeta {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub columns: Vec<AtlasColumn>,
    pub created_at: String,
    pub updated_at: String,
    /// Of `board.json` as read; a save that sends it replaces only that version. Never stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

/// The pull request linked to a card; merged moves the card to done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasPullRequest {
    pub repo: String,
    pub number: i64,
    pub url: String,
    pub state: AtlasPullState,
}

/// Card frontmatter; the Markdown body is `description`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasCard {
    pub id: String,
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub priority: AtlasPriority,
    #[serde(default)]
    pub project_path: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning: Option<String>,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub attachments: Vec<String>,
    /// Composer mention spans of the description, kept as stored.
    #[serde(default)]
    pub mentions: Vec<Map<String, Value>>,
    #[serde(default)]
    pub author: AtlasAuthor,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<AtlasPullRequest>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

/// A board with its cards, as the window gets it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasBoard {
    #[serde(flatten)]
    pub meta: AtlasBoardMeta,
    pub space: AtlasSpace,
    pub path: String,
    pub cards: Vec<AtlasCard>,
    /// Card files that could not be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub damaged: Vec<String>,
}

impl Validate for AtlasColumn {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 60, path, "id")?;
        len(&self.title, 1, 60, path, "title")
    }
}

impl Validate for AtlasBoardMeta {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 80, path, "id")?;
        len(&self.name, 1, 80, path, "name")?;
        icon(&self.icon, path)?;
        count(self.columns.len(), 1, 20, path, "columns")?;
        self.columns.validate(&join(path, "columns"))
    }
}

impl Validate for AtlasCard {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 80, path, "id")?;
        len(&self.title, 1, 160, path, "title")?;
        len(&self.status, 1, 60, path, "status")?;
        len(&self.description, 0, 20_000, path, "description")?;
        opt_len(&self.milestone, 0, 200, path, "milestone")
    }
}

impl Validate for AtlasBoard {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.meta.validate(path)?;
        atlas_path(&self.path, path, "path")?;
        self.cards.validate(&join(path, "cards"))
    }
}

parsed!(AtlasColumn, AtlasBoardMeta, AtlasCard, AtlasBoard);
