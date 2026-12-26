//! The cards an agent can put into its answer: `data` of the card tools.

use fl_proto::check::{count, ensure, join, len, opt_len, trimmed};
use fl_proto::module_marketplace::MarketplaceCategory;
use fl_proto::modules::module_id;
use fl_proto::{Issue, Validate, parsed};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::review::ReviewSeverity;

/// A module offered for installation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleCardItem {
    pub name: String,
    pub title: String,
    pub publisher: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<MarketplaceCategory>,
    /// Catalog it was found in. Absent: installed from a folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A file handed to the person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCardItem {
    /// Canonical absolute path.
    pub path: String,
    /// Path as shown: relative to the working folder when inside it.
    pub shown: String,
    pub name: String,
    pub bytes: u64,
    /// Set for pictures, which get a thumbnail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Outside the working folder: the built-in viewer cannot open it.
    pub outside: bool,
}

/// One reported defect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardFinding {
    pub file: String,
    pub line: u64,
    pub severity: ReviewSeverity,
    pub summary: String,
    pub failure: String,
}

/// One card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentCard {
    ModuleCards {
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        modules: Vec<ModuleCardItem>,
    },
    FileCards {
        #[serde(skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        files: Vec<FileCardItem>,
    },
    ChatCard {
        /// Id the chat gets when started, so its existence says whether it was.
        #[serde(rename = "chatId")]
        chat_id: String,
        title: String,
        brief: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    FindingsCard {
        findings: Vec<CardFinding>,
    },
    ChapterCard {
        title: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
}

/// The card a tool result holds. Only the card tools draw one, and only of their own kind.
pub fn read_card(tool: Option<&str>, data: &Value) -> Option<AgentCard> {
    let kind = match tool? {
        "module_suggest" | "module_install_folder" => "module_cards",
        "send_file" => "file_cards",
        "suggest_new_chat" => "chat_card",
        "report_findings" => "findings_card",
        "mark_chapter" => "chapter_card",
        _ => return None,
    };
    if data.get("kind")?.as_str()? != kind {
        return None;
    }
    AgentCard::parse(data.clone()).ok()
}

impl Validate for ModuleCardItem {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        module_id(&self.name, path, "name")?;
        len(&self.title, 1, 100, path, "title")?;
        len(&self.publisher, 0, 100, path, "publisher")
    }
}

impl Validate for FileCardItem {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.path, 1, usize::MAX, path, "path")?;
        len(&self.shown, 1, usize::MAX, path, "shown")?;
        len(&self.name, 1, usize::MAX, path, "name")
    }
}

impl Validate for CardFinding {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.file, 1, 1000, path, "file")?;
        ensure(self.line >= 1, path, "line", "Expected a positive number")?;
        trimmed(&mut self.summary, 1, 200, path, "summary")?;
        trimmed(&mut self.failure, 1, 1500, path, "failure")
    }
}

impl Validate for AgentCard {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            AgentCard::ModuleCards { reason, modules } => {
                opt_len(reason, 0, 300, path, "reason")?;
                count(modules.len(), 1, 4, path, "modules")?;
                modules.validate(&join(path, "modules"))
            }
            AgentCard::FileCards { caption, files } => {
                opt_len(caption, 0, 300, path, "caption")?;
                count(files.len(), 1, 10, path, "files")?;
                files.validate(&join(path, "files"))
            }
            AgentCard::ChatCard {
                chat_id,
                title,
                brief,
                reason,
            } => {
                ensure(chat_id.starts_with("s_"), path, "chatId", "Invalid string")?;
                len(chat_id, 0, 128, path, "chatId")?;
                len(title, 1, 72, path, "title")?;
                len(brief, 1, usize::MAX, path, "brief")?;
                opt_len(reason, 0, 300, path, "reason")
            }
            AgentCard::FindingsCard { findings } => {
                count(findings.len(), 1, 30, path, "findings")?;
                findings.validate(&join(path, "findings"))
            }
            AgentCard::ChapterCard { title, summary } => {
                len(title, 1, 60, path, "title")?;
                opt_len(summary, 0, 160, path, "summary")
            }
        }
    }
}

parsed!(ModuleCardItem, FileCardItem, CardFinding, AgentCard);
