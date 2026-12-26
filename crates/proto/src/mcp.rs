//! Contract between the runtime and the window for MCP servers.

mod app;
mod draft;
mod name;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::check::{ensure, join, len, opt_len, opt_trimmed, some, strings};
use crate::{Issue, Validate, parsed, str_enum};

pub use app::{
    MAX_MCP_APP_HTML, MCP_APP_MIME, McpApp, McpAppCsp, McpAppMeta, McpAppPermissions, McpAppResult,
    McpKind, McpResultData, McpResultKind, NoOptions,
};
pub use draft::{
    McpCatalog, McpDraft, McpDraftServer, McpField, McpFieldFormat, McpFound, McpFoundServer,
    McpHostApp, check_mcp_found,
};
pub use name::{distinct_mcp_tool_name, mcp_tool_name};

str_enum!(
    /// Why a server does not work, decided from typed errors.
    McpProblemKind {
        SignIn = "sign_in", KeyRejected = "key_rejected", ClientId = "client_id",
        RuntimeMissing = "runtime_missing", NotMcp = "not_mcp", Unreachable = "unreachable",
        Timeout = "timeout", Exited = "exited", InvalidConfig = "invalid_config", Other = "other",
    }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpProblem {
    pub kind: McpProblemKind,
    /// The original message.
    pub detail: String,
    /// The program that is missing, for `runtime_missing`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<i64>,
}

str_enum!(
    /// `default` follows the MCP permission of the access mode, `off` hides the tool from the agent.
    McpAccess { Default = "default", Allow = "allow", Ask = "ask", Off = "off" }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolView {
    /// Name the model calls, `mcp_<server>_<tool>`.
    pub id: String,
    /// Name inside the server.
    pub name: String,
    pub title: String,
    pub description: String,
    /// What the server claims. Shown as a claim and never used to allow a call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// `ui://` address of the widget that shows results of this tool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Callable only by the server's own widgets, never by the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_only: Option<bool>,
    /// In the current access mode a call runs without a question, unless `access` says otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free: Option<bool>,
    pub access: McpAccess,
}

str_enum!(McpServerState {
    Connecting = "connecting", Ready = "ready", Degraded = "degraded", Closed = "closed",
    Failed = "failed",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerView {
    pub id: String,
    /// Name the person gave, else the title the server reports, else the id.
    pub name: String,
    /// `data:` picture, downloaded and size-checked by the runtime.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub kind: McpKind,
    /// Exact address or command line, without secret values.
    pub target: String,
    pub enabled: bool,
    /// Set for a server that a module brings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub state: McpServerState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<McpProblem>,
    /// The person signed in through the browser.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    pub tools: Vec<McpToolView>,
}

/// Changes to a saved server; absent fields stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct McpEdit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// Kept with the other keys, never in the settings file. `Some(None)` (`null`) removes it.
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub client_secret: Option<Option<String>>,
    /// Headers or environment variables. `null` removes one, a missing name stays as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<IndexMap<String, Option<String>>>,
}

/// Names of saved headers or variables; the values stay in the runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerDetail {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// A client secret is saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<bool>,
    /// Remote servers: the address to allow in the service's own app settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redirect: Option<String>,
    pub timeout_ms: u64,
    pub values: Vec<String>,
}

/// Names of headers, variables and fields: 1 to 256 units.
fn name(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    len(text, 1, 256, path, key)
}

impl Validate for McpEdit {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_trimmed(&mut self.name, 0, 256, path, "name")?;
        opt_len(&self.url, 0, 8192, path, "url")?;
        opt_len(&self.command, 0, 2048, path, "command")?;
        if let Some(args) = &self.args {
            strings(args, 128, 0, 8192, path, "args")?;
        }
        opt_len(&self.cwd, 0, 2048, path, "cwd")?;
        if let Some(timeout) = self.timeout_ms {
            ensure(
                (1000..=300_000).contains(&timeout),
                path,
                "timeoutMs",
                "Expected a number from 1000 to 300000",
            )?;
        }
        opt_trimmed(&mut self.client_id, 0, 512, path, "clientId")?;
        if let Some(secret) = &mut self.client_secret {
            opt_trimmed(secret, 1, 8192, path, "clientSecret")?;
        }
        for (key, value) in self.values.iter().flatten() {
            name(key, &join(path, "values"), key)?;
            opt_len(value, 0, 8192, &join(path, "values"), key)?;
        }
        Ok(())
    }
}

parsed!(McpEdit);
