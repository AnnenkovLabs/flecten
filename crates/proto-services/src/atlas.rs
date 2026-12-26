//! Contract of Atlas: the runtime that owns the files, the agent tool and the window share it.

mod board;
mod canvas;

pub use board::*;
pub use canvas::*;

use fl_proto::check::{join, len, opt_len, strings};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// `<project>/.atlas/`, committed with the project.
pub const ATLAS_PROJECT_DIR: &str = ".atlas";
/// `<profile>/atlas/`.
pub const ATLAS_PERSONAL_DIR: &str = "atlas";

str_enum!(LocalAtlasSpace { Project = "project", Personal = "personal" });
str_enum!(
    /// `server` is the personal space of the linked server: it is never a folder on this computer.
    AtlasSpace { Project = "project", Personal = "personal", Server = "server" }
);
str_enum!(AtlasKind { Page = "page", Board = "board", Canvas = "canvas", Folder = "folder" });
str_enum!(AtlasTrashKind {
    Page = "page", Board = "board", Canvas = "canvas", Folder = "folder", Card = "card",
});
str_enum!(
    #[derive(Default)]
    AtlasAuthor { #[default] User = "user", Agent = "agent" }
);
str_enum!(
    #[derive(Default)]
    AtlasPageType {
        #[default] Page = "page", Spec = "spec", Plan = "plan", Milestone = "milestone", Note = "note",
    }
);

/// A path relative to the space root, at most 400 units.
pub fn atlas_path(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    len(text, 1, 400, path, key)
}

fn icon(text: &Option<String>, path: &str) -> Result<(), Issue> {
    opt_len(text, 0, 16, path, "icon")
}

/// YAML frontmatter of a page. Unknown keys are kept when a page is rewritten.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasFrontmatter {
    pub title: String,
    /// One emoji shown before the title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(rename = "type", default)]
    pub page_type: AtlasPageType,
    #[serde(default)]
    pub author: AtlasAuthor,
    pub created: String,
    pub updated: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sessions: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One row of the tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasEntry {
    pub path: String,
    pub kind: AtlasKind,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub page_type: Option<AtlasPageType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<AtlasAuthor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    /// The first words of a page, without markup, for lists that preview it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
}

/// The entries of one space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasTree {
    pub space: AtlasSpace,
    pub root: String,
    pub exists: bool,
    pub entries: Vec<AtlasEntry>,
}

/// A page that links to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasBacklink {
    pub path: String,
    pub title: String,
}

/// An open page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasDocument {
    pub space: AtlasSpace,
    pub path: String,
    pub text: String,
    /// SHA-256 hex of `text`; writes must name the revision they replace.
    pub revision: String,
    pub backlinks: Vec<AtlasBacklink>,
    /// Source files changed in git after the page's `updated`.
    pub outdated: Vec<String>,
    pub proposals: u64,
}

/// An agent's change to a page of the user waits here until the user decides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasProposal {
    pub id: String,
    pub space: AtlasSpace,
    pub path: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub session_id: Option<String>,
    pub summary: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub base_revision: Option<String>,
    pub base: String,
    pub text: String,
    pub created_at: String,
}

/// A deleted item that can still be restored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasTrashItem {
    pub id: String,
    pub path: String,
    pub kind: AtlasTrashKind,
    pub title: String,
    pub deleted_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasSearchHit {
    pub space: AtlasSpace,
    pub path: String,
    pub title: String,
    pub line: u64,
    pub excerpt: String,
}

str_enum!(AtlasUnfinishedState {
    Interrupted = "interrupted", Running = "running", Waiting = "waiting",
    Stopped = "stopped", Unapplied = "unapplied",
});

/// One chat or sandbox of this project that was left before it finished.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasUnfinished {
    pub session_id: String,
    pub title: String,
    pub state: AtlasUnfinishedState,
    /// One line: where the work stopped and what is next.
    #[serde(rename = "where")]
    pub place: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox_id: Option<String>,
}

/// `atlas.changed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AtlasChanged {
    #[serde(rename = "atlas.changed")]
    Changed {
        space: AtlasSpace,
        paths: Vec<String>,
    },
}

impl Validate for AtlasFrontmatter {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.title, 1, 200, path, "title")?;
        icon(&self.icon, path)?;
        if let Some(tags) = &self.tags {
            strings(tags, 40, 0, 60, path, "tags")?;
        }
        opt_len(&self.status, 0, 40, path, "status")?;
        opt_len(&self.milestone, 0, 200, path, "milestone")?;
        if let Some(sources) = &self.sources {
            strings(sources, 50, 0, 400, path, "sources")?;
        }
        if let Some(sessions) = &self.sessions {
            strings(sessions, 200, 0, 200, path, "sessions")?;
        }
        Ok(())
    }
}

impl Validate for AtlasEntry {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        atlas_path(&self.path, path, "path")?;
        icon(&self.icon, path)
    }
}

impl Validate for AtlasTree {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.entries.validate(&join(path, "entries"))
    }
}

impl Validate for AtlasDocument {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        atlas_path(&self.path, path, "path")?;
        self.backlinks
            .iter()
            .try_for_each(|link| atlas_path(&link.path, path, "backlinks"))
    }
}

impl Validate for AtlasProposal {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        atlas_path(&self.path, path, "path")?;
        len(&self.summary, 0, 400, path, "summary")
    }
}

impl Validate for AtlasTrashItem {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        atlas_path(&self.path, path, "path")
    }
}

impl Validate for AtlasSearchHit {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        atlas_path(&self.path, path, "path")
    }
}

impl Validate for AtlasUnfinished {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.place, 0, 300, path, "where")
    }
}

impl Validate for AtlasChanged {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let AtlasChanged::Changed { paths, .. } = self;
        paths
            .iter()
            .try_for_each(|item| atlas_path(item, path, "paths"))
    }
}

parsed!(
    AtlasFrontmatter,
    AtlasEntry,
    AtlasTree,
    AtlasDocument,
    AtlasProposal,
    AtlasTrashItem,
    AtlasSearchHit,
    AtlasUnfinished,
    AtlasChanged,
);
