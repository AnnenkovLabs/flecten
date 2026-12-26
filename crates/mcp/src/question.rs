//! The questions that servers send to the person, and the answers.

use fl_base::json::JsonObject;
use fl_proto::check::{ensure, join, len, opt_len, strings, url};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::Value;

str_enum!(McpElicitationMode {
    Form = "form",
    Url = "url",
    /// A tool call waits for the person to sign in to the server.
    SignIn = "sign_in",
});

str_enum!(McpElicitationAction { Accept = "accept", Decline = "decline", Cancel = "cancel" });

/// A question as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpElicitationRequest {
    pub id: String,
    pub created_at: i64,
    pub server: String,
    pub mode: McpElicitationMode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_schema: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elicitation_id: Option<String>,
}

/// The answer of the person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpElicitationResponse {
    pub action: McpElicitationAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<JsonObject>,
}

impl McpElicitationResponse {
    pub fn new(action: McpElicitationAction) -> Self {
        Self {
            action,
            content: None,
        }
    }
}

impl Validate for McpElicitationResponse {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        for (key, value) in self.content.iter().flatten() {
            let path = join(path, "content");
            len(key, 1, 128, &path, key)?;
            match value {
                Value::String(text) => len(text, 0, 8192, &path, key)?,
                Value::Array(_) => {
                    let items = Vec::<String>::deserialize(value)
                        .map_err(|_| Issue::at(&path, key, "Invalid input"))?;
                    strings(&items, 128, 0, 8192, &path, key)?;
                }
                Value::Number(_) | Value::Bool(_) => {}
                Value::Null | Value::Object(_) => {
                    return Err(Issue::at(&path, key, "Invalid input"));
                }
            }
        }
        Ok(())
    }
}

/// The question as it comes from a server: a form, or an address to open.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Asked {
    pub mode: Option<McpElicitationMode>,
    pub message: String,
    pub requested_schema: Option<Value>,
    pub url: Option<String>,
    pub elicitation_id: Option<String>,
}

impl Validate for Asked {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.message, 1, 4000, path, "message")?;
        if self.mode == Some(McpElicitationMode::Url) {
            self.requested_schema = None;
            opt_len(&self.elicitation_id, 1, 512, path, "elicitationId")?;
            let address = self
                .url
                .as_mut()
                .ok_or_else(|| Issue::at(path, "url", "Invalid URL"))?;
            return url(address, path, "url").map(drop);
        }
        ensure(
            self.mode != Some(McpElicitationMode::SignIn),
            path,
            "mode",
            "Invalid input",
        )?;
        (self.url, self.elicitation_id) = (None, None);
        let form = self.requested_schema.as_ref().is_some_and(|schema| {
            let names = |list: &Value| {
                list.as_array()
                    .is_some_and(|list| list.iter().all(Value::is_string))
            };
            schema["type"] == "object"
                && schema["properties"].is_object()
                && schema.get("required").is_none_or(names)
        });
        ensure(
            form,
            path,
            "requestedSchema",
            "Expected an object schema with properties",
        )
    }
}

parsed!(McpElicitationResponse, Asked);
