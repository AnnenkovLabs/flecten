//! MCP App widgets and the data of a finished MCP tool call.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::check::{len, some, utf16_len};
use crate::{Issue, Validate, parsed, str_enum};

pub const MCP_APP_MIME: &str = "text/html;profile=mcp-app";
pub const MAX_MCP_APP_HTML: usize = 8 * 1024 * 1024;

str_enum!(McpKind { Local = "local", Remote = "remote" });

/// An options object whose contents are not used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct NoOptions {}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppCsp {
    #[serde(
        default,
        deserialize_with = "domains",
        skip_serializing_if = "Option::is_none"
    )]
    pub connect_domains: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "domains",
        skip_serializing_if = "Option::is_none"
    )]
    pub resource_domains: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "domains",
        skip_serializing_if = "Option::is_none"
    )]
    pub frame_domains: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "domains",
        skip_serializing_if = "Option::is_none"
    )]
    pub base_uri_domains: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppPermissions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<NoOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<NoOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geolocation: Option<NoOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clipboard_write: Option<NoOptions>,
}

/// A server's widget wishes. A part that does not fit is dropped, not an error.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppMeta {
    #[serde(
        default,
        deserialize_with = "lenient_csp",
        skip_serializing_if = "Option::is_none"
    )]
    pub csp: Option<McpAppCsp>,
    #[serde(
        default,
        deserialize_with = "lenient_permissions",
        skip_serializing_if = "Option::is_none"
    )]
    pub permissions: Option<McpAppPermissions>,
    #[serde(
        default,
        deserialize_with = "lenient_flag",
        skip_serializing_if = "Option::is_none"
    )]
    pub prefers_border: Option<bool>,
}

/// A widget's page with its wishes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpApp {
    #[serde(
        default,
        deserialize_with = "lenient_csp",
        skip_serializing_if = "Option::is_none"
    )]
    pub csp: Option<McpAppCsp>,
    #[serde(
        default,
        deserialize_with = "lenient_permissions",
        skip_serializing_if = "Option::is_none"
    )]
    pub permissions: Option<McpAppPermissions>,
    #[serde(
        default,
        deserialize_with = "lenient_flag",
        skip_serializing_if = "Option::is_none"
    )]
    pub prefers_border: Option<bool>,
    pub html: String,
    /// The server is not connected, so this is the copy kept from the last time.
    pub saved: bool,
}

str_enum!(McpResultKind { Mcp = "mcp" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpAppResult {
    pub uri: String,
    /// The original `CallToolResult`; absent when it is too large to keep.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Map<String, Value>>,
}

/// `data` of a finished MCP tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResultData {
    pub kind: McpResultKind,
    pub server: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    pub tool: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub structured_content: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<McpAppResult>,
}

fn domains<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<String>>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let list: Option<Vec<String>> = Vec::deserialize(value).ok();
    Ok(list.filter(|list| list.len() <= 100 && list.iter().all(|domain| utf16_len(domain) <= 512)))
}

fn object(value: Value) -> Option<Value> {
    value.is_object().then_some(value)
}

fn lenient_csp<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<McpAppCsp>, D::Error> {
    let value = object(Value::deserialize(deserializer)?);
    Ok(value.and_then(|value| McpAppCsp::deserialize(value).ok()))
}

fn lenient_permissions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<McpAppPermissions>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    // Each permission must itself be an object.
    let fits = value.as_object().is_some_and(|map| {
        ["camera", "microphone", "geolocation", "clipboardWrite"]
            .iter()
            .all(|key| map.get(*key).is_none_or(Value::is_object))
    });
    Ok(fits
        .then(|| McpAppPermissions::deserialize(value).ok())
        .flatten())
}

fn lenient_flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<bool>, D::Error> {
    Ok(Value::deserialize(deserializer)?.as_bool())
}

impl Validate for McpAppMeta {
    fn validate(&mut self, _path: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for McpApp {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.html, 0, MAX_MCP_APP_HTML, path, "html")
    }
}

parsed!(McpAppMeta, McpApp);
