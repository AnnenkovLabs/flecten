//! What a server says about itself and its tools.

use fl_base::json::JsonObject;
use serde::{Deserialize, Deserializer};

use crate::icon::McpIconSource;

/// The server as it introduces itself.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInfo {
    pub name: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub website_url: Option<String>,
    #[serde(default)]
    pub icons: Vec<McpIconSource>,
}

/// Claims of the server about a tool. They grant nothing.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct McpToolAnnotations {
    pub title: Option<String>,
    pub read_only_hint: Option<bool>,
    pub destructive_hint: Option<bool>,
}

/// A tool as the server lists it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDefinition {
    pub name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    pub input_schema: JsonObject,
    #[serde(default)]
    pub annotations: McpToolAnnotations,
    #[serde(default)]
    pub icons: Vec<McpIconSource>,
    #[serde(rename = "_meta", default)]
    pub meta: Option<JsonObject>,
}

impl McpToolDefinition {
    fn given_title(&self) -> Option<&str> {
        self.title.as_deref().or(self.annotations.title.as_deref())
    }

    /// The title for people.
    pub fn display_title(&self) -> &str {
        self.given_title().unwrap_or(&self.name)
    }

    /// The description for the model: where the tool comes from and what it does.
    pub(crate) fn model_description(&self, server: &str) -> String {
        let title = self.given_title().filter(|title| !title.is_empty());
        let title = title.map(|title| format!("{title}. ")).unwrap_or_default();
        let given = self.description.as_deref().unwrap_or_default();
        format!("{title}MCP server \"{server}\". {given}")
            .trim()
            .to_owned()
    }
}

/// Names and addresses of a server have at least one character.
pub(crate) fn filled<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let text = String::deserialize(deserializer)?;
    if text.is_empty() {
        return Err(serde::de::Error::custom("expected at least 1 character"));
    }
    Ok(text)
}
