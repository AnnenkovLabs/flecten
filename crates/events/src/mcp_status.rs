//! The state of an MCP server as the runtime reports it.

use fl_proto::mcp::McpProblem;
use fl_proto::str_enum;
use serde::Serialize;

pub use fl_proto::mcp::McpServerState;

str_enum!(TokenStorage { SecureStore = "secure-store" });

/// What a server with OAuth will be allowed to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpOAuthConsent {
    pub server: String,
    pub url: String,
    pub scopes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    pub token_storage: TokenStorage,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatus {
    pub id: String,
    pub state: McpServerState,
    pub tools: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<McpProblem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_retry_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_templates: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompts: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oauth: Option<McpOAuthConsent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logs: Option<Vec<String>>,
}

impl McpServerStatus {
    /// A status with nothing but the state.
    pub fn new(id: &str, state: McpServerState) -> Self {
        Self {
            id: id.into(),
            state,
            tools: 0,
            available: None,
            protocol: None,
            error: None,
            last_error: None,
            problem: None,
            next_retry_at: None,
            resources: None,
            resource_templates: None,
            prompts: None,
            diagnostics: None,
            read_only: None,
            oauth: None,
            logs: None,
        }
    }
}
