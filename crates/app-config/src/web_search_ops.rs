use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result};
use fl_config::{HarnessConfig, ToolsConfig};
use fl_ports::SandboxPolicy;
use fl_proto::web_search::{WebSearchConfig, WebSearchProviderId, WebSearchTestResult};
use serde_json::Value;

use crate::{config_secrets, merge_secrets, sandbox_for};

/// One search run for the "Test" button, with all a tool context needs.
pub struct WebSearchCheck {
    pub provider: WebSearchProviderId,
    pub web_search: WebSearchConfig,
    pub query: String,
    pub cwd: PathBuf,
    pub limits: ToolsConfig,
    pub sandbox: Option<Arc<dyn SandboxPolicy>>,
    pub secrets: Vec<String>,
}

/// Runs one search with the web tools.
pub type WebSearchTester =
    Arc<dyn Fn(WebSearchCheck) -> BoxFuture<'static, WebSearchTestResult> + Send + Sync>;

/// A `webSearch.test` command.
#[derive(Debug, Clone, PartialEq)]
pub struct WebSearchCommand {
    pub provider_id: WebSearchProviderId,
    pub query: Option<String>,
    pub config: Option<Value>,
}

/// Reads a `webSearch.test` command.
pub fn parse_web_search_test_command(command: &JsonObject) -> Result<WebSearchCommand> {
    let id = command.get("providerId").cloned().unwrap_or(Value::Null);
    let provider_id = fl_base::json::from_value(id.clone())
        .map_err(|_| Error::invalid(format!("Unknown web search provider: {id}")))?;
    Ok(WebSearchCommand {
        provider_id,
        query: command
            .get("query")
            .and_then(Value::as_str)
            .map(str::to_owned),
        config: command.get("config").cloned(),
    })
}

/// Tries a provider with the settings as edited on screen, saved or not.
pub async fn run_web_search_test(
    input: WebSearchCommand,
    current: &HarnessConfig,
    cwd: &Path,
    tester: &WebSearchTester,
) -> Result<WebSearchTestResult> {
    let query = input.query.as_deref().map(fl_base::strings::trim);
    let query = query
        .filter(|q| !q.is_empty())
        .unwrap_or("flecten AI coding agent");
    let mut config = current.clone();
    if let Some(edited @ Value::Object(_)) = input.config {
        let parsed = WebSearchConfig::parse(edited)
            .map_err(|issue| Error::invalid(format!("{} {}", issue.path, issue.message)))?;
        config.web_search = Some(parsed);
        config = merge_secrets(&config, current, &[])?;
    }
    let web_search = match &config.web_search {
        Some(web_search) => web_search.clone(),
        None => WebSearchConfig::parse(Value::Object(JsonObject::new()))
            .map_err(|issue| Error::invalid(issue.message))?,
    };
    Ok(tester(WebSearchCheck {
        provider: input.provider_id,
        web_search,
        query: query.to_owned(),
        cwd: cwd.to_owned(),
        limits: config.tools,
        sandbox: sandbox_for(&config, cwd),
        secrets: config_secrets(&config),
    })
    .await)
}
