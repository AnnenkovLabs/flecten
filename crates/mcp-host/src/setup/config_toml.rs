//! The `config.toml` of Codex.

use fl_proto::mcp::McpDraft;
use indexmap::IndexMap;
use serde::Deserialize;

use super::draft::token_of;
use super::source::{DraftContext, ServerSource, server_draft};

#[derive(Deserialize)]
struct CodexServer {
    command: Option<String>,
    args: Option<Vec<String>>,
    env: Option<IndexMap<String, String>>,
    cwd: Option<String>,
    url: Option<String>,
    bearer_token_env_var: Option<String>,
    http_headers: Option<IndexMap<String, String>>,
    env_http_headers: Option<IndexMap<String, String>>,
    enabled: Option<bool>,
}

/// Drafts of a Codex `config.toml`, or nothing when the text is not one.
pub(crate) fn toml_drafts(text: &str, context: &mut DraftContext<'_>) -> Option<Vec<McpDraft>> {
    let value: toml::Table = toml::from_str(text).ok()?;
    let servers = value.get("mcp_servers")?.as_table()?;
    let mut drafts = Vec::new();
    for (name, entry) in servers {
        let Ok(server) = entry.clone().try_into::<CodexServer>() else {
            continue;
        };
        if context.skip_disabled && server.enabled == Some(false) {
            continue;
        }
        let mut headers = server.http_headers.unwrap_or_default();
        for (header, variable) in server.env_http_headers.unwrap_or_default() {
            headers.insert(header, token_of(&variable));
        }
        if let Some(variable) = server.bearer_token_env_var.filter(|name| !name.is_empty()) {
            headers.insert(
                "Authorization".into(),
                format!("Bearer {}", token_of(&variable)),
            );
        }
        let source = ServerSource {
            name: Some(name.clone()),
            url: server.url,
            headers,
            command: server.command,
            args: server.args.unwrap_or_default(),
            env: server.env.unwrap_or_default(),
            cwd: server.cwd,
            ..ServerSource::default()
        };
        drafts.extend(server_draft(source, context));
    }
    Some(drafts)
}
