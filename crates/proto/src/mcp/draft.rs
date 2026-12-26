//! Servers that are recognized but not added yet.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::{McpKind, name};
use crate::check::{count, join, len, opt_len, strings};
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(
    #[derive(Default)]
    McpFieldFormat { #[default] String = "string", Number = "number", Boolean = "boolean", File = "file", Folder = "folder" }
);

/// A value the person gives before a server can start. `key` stands as `${key}` in the draft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpField {
    pub key: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub required: bool,
    pub secret: bool,
    #[serde(default)]
    pub format: McpFieldFormat,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum McpDraftServer {
    Remote {
        url: String,
        #[serde(default)]
        headers: IndexMap<String, String>,
    },
    Local {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: IndexMap<String, String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDraft {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    /// Publisher name in the registry, or the domain of the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// Where the picture comes from: an `https:` address or a file of an unpacked extension.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_source: Option<String>,
    /// The same picture as `data:`, loaded and size-checked by the runtime.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub server: McpDraftServer,
    #[serde(default)]
    pub fields: Vec<McpField>,
    /// The program of a local server is not installed here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
    /// Id of a saved server with the same address or command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpCatalog {
    pub entries: Vec<McpDraft>,
    /// False when the public registry did not answer; the built-in list is still there.
    pub registry: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpFoundServer {
    pub id: String,
    pub kind: McpKind,
    pub target: String,
    pub added: bool,
}

str_enum!(McpHostApp {
    ClaudeCode = "claude-code", ClaudeDesktop = "claude-desktop", Codex = "codex", Cursor = "cursor",
    Vscode = "vscode", Windsurf = "windsurf", Gemini = "gemini", Zed = "zed",
});

/// Servers saved in another program on this computer. Secret values never leave the runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpFound {
    pub app: McpHostApp,
    pub servers: Vec<McpFoundServer>,
}

/// Checks the ids of a scan result.
pub fn check_mcp_found(found: &[McpFound]) -> Result<(), Issue> {
    found
        .iter()
        .flat_map(|app| &app.servers)
        .try_for_each(|server| name(&server.id, "", "id"))
}

fn pairs(map: &IndexMap<String, String>, path: &str) -> Result<(), Issue> {
    map.iter().try_for_each(|(key, value)| {
        name(key, path, key)?;
        len(value, 0, 8192, path, key)
    })
}

impl Validate for McpField {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        name(&self.key, path, "key")?;
        len(&self.label, 1, 256, path, "label")?;
        opt_len(&self.description, 0, 2000, path, "description")?;
        opt_len(&self.value, 0, 8192, path, "value")?;
        opt_len(&self.placeholder, 0, 8192, path, "placeholder")?;
        self.choices.as_deref().map_or(Ok(()), |choices| {
            strings(choices, 200, 0, 8192, path, "choices")
        })
    }
}

impl Validate for McpDraftServer {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            McpDraftServer::Remote { url, headers } => {
                len(url, 1, 8192, path, "url")?;
                pairs(headers, &join(path, "headers"))
            }
            McpDraftServer::Local {
                command,
                args,
                env,
                cwd,
            } => {
                len(command, 1, 2048, path, "command")?;
                strings(args, 128, 0, 8192, path, "args")?;
                pairs(env, &join(path, "env"))?;
                opt_len(cwd, 0, 2048, path, "cwd")
            }
        }
    }
}

impl Validate for McpDraft {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        name(&self.id, path, "id")?;
        len(&self.name, 1, 256, path, "name")?;
        opt_len(&self.description, 0, 2000, path, "description")?;
        opt_len(&self.website, 0, 2048, path, "website")?;
        opt_len(&self.publisher, 0, 256, path, "publisher")?;
        opt_len(&self.icon_source, 0, 2048, path, "iconSource")?;
        self.server.validate(&join(path, "server"))?;
        count(self.fields.len(), 0, 64, path, "fields")?;
        self.fields.validate(&join(path, "fields"))
    }
}

impl Validate for McpCatalog {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.entries.validate(&join(path, "entries"))
    }
}

parsed!(McpField, McpDraftServer, McpDraft, McpCatalog);
