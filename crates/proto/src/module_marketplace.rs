//! Catalogs of installable modules.

use serde::{Deserialize, Serialize};

use crate::check::{ensure, join, len, url};
use crate::modules::module_id;
use crate::{Issue, Validate, parsed, str_enum};

/// An HTTPS catalog URL without credentials or a fragment; trimmed in place.
pub fn marketplace_url(text: &mut String, path: &str, key: &str) -> Result<(), Issue> {
    let parsed = url(text, path, key)?;
    len(text, 0, 2048, path, key)?;
    let ok = parsed.scheme() == "https"
        && parsed.username().is_empty()
        && parsed.password().is_none_or(str::is_empty)
        && parsed.fragment().is_none_or(str::is_empty);
    ensure(
        ok,
        path,
        key,
        "Use an HTTPS catalog URL without credentials or a fragment",
    )
}

/// A lowercase SHA-256 hash.
pub fn module_revision(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    len(text, 64, 64, path, key)?;
    let ok = text
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    ensure(ok, path, key, "Use a lowercase SHA-256 hash")
}

str_enum!(MarketplaceCategory { Workflow = "workflow", Interface = "interface", Platform = "platform" });
str_enum!(PlatformScope { Session = "session", Project = "project" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceEntry {
    pub source: String,
    pub name: String,
    pub title: String,
    pub publisher: String,
    pub category: MarketplaceCategory,
    pub description: String,
    pub version: String,
    pub revision: String,
    pub requires: Vec<String>,
    pub capabilities: Vec<String>,
    pub native: bool,
    pub interface: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform_scope: Option<PlatformScope>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketplaceSource {
    pub id: String,
    pub name: String,
    pub bundled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketplaceError {
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MarketplaceState {
    pub sources: Vec<MarketplaceSource>,
    pub entries: Vec<MarketplaceEntry>,
    pub errors: Vec<MarketplaceError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum MarketplaceAction {
    List {
        #[serde(skip_serializing_if = "Option::is_none")]
        refresh: Option<bool>,
    },
    AddSource {
        url: String,
    },
    RemoveSource {
        url: String,
    },
    Install {
        source: String,
        name: String,
        revision: String,
    },
}

impl Validate for MarketplaceEntry {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        module_id(&self.name, path, "name")?;
        len(&self.title, 1, 100, path, "title")?;
        len(&self.publisher, 1, 100, path, "publisher")?;
        module_revision(&self.revision, path, "revision")?;
        self.requires
            .iter()
            .try_for_each(|name| module_id(name, path, "requires"))
    }
}

impl Validate for MarketplaceState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.entries.validate(&join(path, "entries"))
    }
}

impl Validate for MarketplaceAction {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            MarketplaceAction::List { .. } => Ok(()),
            MarketplaceAction::AddSource { url } | MarketplaceAction::RemoveSource { url } => {
                marketplace_url(url, path, "url")
            }
            MarketplaceAction::Install {
                source,
                name,
                revision,
            } => {
                len(source, 1, 2048, path, "source")?;
                module_id(name, path, "name")?;
                module_revision(revision, path, "revision")
            }
        }
    }
}

parsed!(MarketplaceEntry, MarketplaceState, MarketplaceAction);
