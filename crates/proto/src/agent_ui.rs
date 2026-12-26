//! What an agent can do in the open window.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::check::{ensure, opt_number};
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(AgentUiPane {
    Changes = "changes", File = "file", Terminal = "terminal", Ide = "ide", Review = "review",
    Twin = "twin", Atlas = "atlas", Kanban = "kanban", Pull = "pull", History = "history",
    Subagent = "subagent", Browser = "browser",
});
str_enum!(
    /// Settings pages the window draws.
    SettingsPage {
        General = "general", Appearance = "appearance", Themes = "themes", Remote = "remote",
        Computers = "computers", Server = "server", Models = "models", Providers = "providers",
        Permissions = "permissions", Tools = "tools", Schedule = "schedule",
        Dictionary = "dictionary", Browser = "browser", Mcp = "mcp", Hooks = "hooks", Skills = "skills",
        Modules = "modules", About = "about",
    }
);
str_enum!(ChatPlace { Main = "main", Split = "split" });

/// One action for the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum AgentUiAction {
    #[serde(rename = "layout")]
    Layout,
    #[serde(rename = "pane.open")]
    PaneOpen {
        pane: AgentUiPane,
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    #[serde(rename = "pane.close")]
    PaneClose,
    #[serde(rename = "sidebar")]
    Sidebar { open: bool },
    #[serde(rename = "chat.open", rename_all = "camelCase")]
    ChatOpen {
        session_id: String,
        place: ChatPlace,
    },
    #[serde(rename = "settings.open")]
    SettingsOpen {
        #[serde(skip_serializing_if = "Option::is_none")]
        page: Option<SettingsPage>,
    },
    #[serde(rename = "appearance.read")]
    AppearanceRead,
    #[serde(rename = "appearance.change")]
    AppearanceChange {
        #[serde(skip_serializing_if = "Option::is_none")]
        theme: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
        scale: Option<f64>,
    },
    #[serde(rename = "notify")]
    Notify { title: String, message: String },
    #[serde(rename = "draft")]
    Draft { text: String },
    #[serde(rename = "reveal")]
    Reveal { path: String },
    #[serde(rename = "editor")]
    Editor {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<u64>,
    },
}

/// Payload of the `agent.ui` event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUiEvent {
    pub id: String,
    pub session_id: String,
    /// A window that receives a replayed, old action leaves it alone.
    pub sent_at: i64,
    pub action: AgentUiAction,
}

/// The `agent.ui.result` command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentUiResult {
    pub id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Validate for AgentUiAction {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            AgentUiAction::PaneOpen { line, .. } | AgentUiAction::Editor { line, .. } => {
                ensure(*line != Some(0), path, "line", "Expected a positive number")
            }
            _ => Ok(()),
        }
    }
}

parsed!(AgentUiAction);
