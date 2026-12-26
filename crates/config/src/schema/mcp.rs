use fl_base::{Error, Result};
use fl_proto::str_enum;
use indexmap::IndexMap;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

str_enum!(McpProtocol { Auto = "auto", Legacy = "legacy", V20260728 = "2026-07-28" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct McpOAuthConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    pub scopes: Vec<String>,
}

fn yes() -> bool {
    true
}

fn timeout() -> u64 {
    60_000
}

fn auto() -> McpProtocol {
    McpProtocol::Auto
}

/// A server reached over HTTP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpHttpServerConfig {
    pub url: String,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oauth: Option<McpOAuthConfig>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "timeout")]
    pub timeout_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_tools: Option<Vec<String>>,
    /// Read from older files and module manifests, and ignored.
    #[serde(skip_serializing)]
    pub max_tools: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off_tools: Option<Vec<String>>,
    /// Which saved values are secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Present only in the settings file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<IndexMap<String, String>>,
}

/// A server started as a child process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpStdioServerConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: IndexMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "auto")]
    pub protocol: McpProtocol,
    #[serde(default = "timeout")]
    pub timeout_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_tools: Option<Vec<String>>,
    #[serde(skip_serializing)]
    pub max_tools: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off_tools: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// One MCP server: an entry with `url` is HTTP, any other is a process.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum McpServerConfig {
    Http(McpHttpServerConfig),
    Stdio(McpStdioServerConfig),
}

impl<'de> Deserialize<'de> for McpServerConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if value.get("url").is_some() {
            fl_base::json::from_value(value).map(Self::Http)
        } else {
            fl_base::json::from_value(value).map(Self::Stdio)
        }
        .map_err(D::Error::custom)
    }
}

impl McpServerConfig {
    pub fn is_http(&self) -> bool {
        matches!(self, Self::Http(_))
    }

    pub fn enabled(&self) -> bool {
        match self {
            Self::Http(server) => server.enabled,
            Self::Stdio(server) => server.enabled,
        }
    }

    /// The names of the values that are stored as secrets.
    pub fn secret_names(&self) -> &[String] {
        match self {
            Self::Http(server) => server.secrets.as_deref().unwrap_or_default(),
            Self::Stdio(server) => server.secrets.as_deref().unwrap_or_default(),
        }
    }
}

/// What both kinds of server have in common.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct McpShared<'a> {
    pub timeout_ms: u64,
    pub name: Option<&'a str>,
    pub icon: Option<&'a str>,
    pub website: Option<&'a str>,
    pub description: Option<&'a str>,
    pub read_only: bool,
    /// Only these tools reach the model; empty: all of them.
    pub allow_tools: &'a [String],
    pub off_tools: &'a [String],
    pub context_tokens: Option<u64>,
}

impl McpServerConfig {
    pub fn shared(&self) -> McpShared<'_> {
        macro_rules! shared {
            ($server:expr) => {
                McpShared {
                    timeout_ms: $server.timeout_ms,
                    name: $server.name.as_deref(),
                    icon: $server.icon.as_deref(),
                    website: $server.website.as_deref(),
                    description: $server.description.as_deref(),
                    read_only: $server.read_only == Some(true),
                    allow_tools: $server.allow_tools.as_deref().unwrap_or_default(),
                    off_tools: $server.off_tools.as_deref().unwrap_or_default(),
                    context_tokens: $server.context_tokens,
                }
            };
        }
        match self {
            Self::Http(server) => shared!(server),
            Self::Stdio(server) => shared!(server),
        }
    }
}

/// Checks one server definition from outside the settings, such as a module manifest.
pub fn parse_mcp_server_config(input: Value) -> Result<McpServerConfig> {
    let mut server: McpServerConfig = fl_base::json::read(input)?;
    if matches!(&server, McpServerConfig::Http(http) if http.env.is_some()) {
        return Err(Error::invalid("env: Unrecognized key"));
    }
    crate::validate::mcp_server(&mut server, "").map_err(|i| Error::invalid(i.to_string()))?;
    Ok(server)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    pub servers: IndexMap<String, McpServerConfig>,
}
