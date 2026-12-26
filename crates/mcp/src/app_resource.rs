//! Widgets of servers: their pages, and the calls that a page makes.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result, codes, strings, utf16};
use fl_proto::mcp::{MAX_MCP_APP_HTML, McpApp, McpAppMeta};
use serde_json::{Value, json};

use crate::app_meta::mcp_app_meta;
use crate::catalog::{McpResourceBody, read_resource};
use crate::client::Client;
use crate::connection::McpConnection;
use crate::problem::MCP_FAILED;
use crate::tool::checked_input;

const APP_CALL: Duration = Duration::from_secs(60);

/// `text/html;profile=mcp-app`, in any spelling.
fn is_app_page(mime_type: &str) -> bool {
    let mut parts = mime_type.split(';').map(str::trim);
    let html = parts
        .next()
        .is_some_and(|essence| essence.eq_ignore_ascii_case("text/html"));
    let profile = parts
        .filter_map(|part| part.split_once('='))
        .find(|(name, _)| name.eq_ignore_ascii_case("profile"));
    html && profile.is_some_and(|(_, value)| value.trim_matches('"') == "mcp-app")
}

fn connected(connection: &McpConnection) -> Result<Arc<Client>> {
    let missing = || {
        Error::new(
            MCP_FAILED,
            format!("MCP server {} is not connected", connection.id()),
        )
    };
    connection.client().ok_or_else(missing)
}

/// The whole `resources/read` result, for a page that asks for it.
pub fn read_mcp_resource(
    connection: &McpConnection,
    uri: &str,
) -> BoxFuture<'static, Result<JsonObject>> {
    let (connection, uri) = (connection.clone(), uri.to_owned());
    Box::pin(async move { connected(&connection)?.read_resource(&uri).await })
}

/// The page of a widget, read once per connection.
pub fn read_mcp_app(connection: &McpConnection, uri: &str) -> BoxFuture<'static, Result<McpApp>> {
    let (connection, uri) = (connection.clone(), uri.to_owned());
    Box::pin(async move { read_app(&connection, &uri).await })
}

async fn read_app(connection: &McpConnection, uri: &str) -> Result<McpApp> {
    if !uri.starts_with("ui://") {
        return Err(Error::invalid("A widget address starts with ui://"));
    }
    let kept = connection
        .lock()
        .live
        .as_ref()
        .and_then(|live| live.apps.get(uri).cloned());
    if let Some(kept) = kept {
        return Ok(kept);
    }
    let client = connected(connection)?;
    let mut contents = read_resource(&client, uri).await?;
    let index = contents
        .iter()
        .position(|content| content.uri == uri)
        .unwrap_or(0);
    let content = contents.swap_remove(index);
    if !content.mime_type.as_deref().is_some_and(is_app_page) {
        return Err(Error::invalid("The resource is not an MCP app page"));
    }
    let html = match content.body {
        McpResourceBody::Text { text } => text,
        McpResourceBody::Blob { blob } => {
            let bytes = STANDARD.decode(blob.trim());
            strings::lossy(
                bytes.map_err(|_| Error::invalid("The MCP app page is not valid Base64"))?,
            )
        }
    };
    if utf16::len(&html) > MAX_MCP_APP_HTML {
        return Err(Error::new(
            codes::TOO_LARGE,
            "The MCP app page is too large",
        ));
    }
    let ui = |meta: Option<JsonObject>| meta?.shift_remove("ui").filter(|ui| !ui.is_null());
    let meta = match ui(content.meta) {
        Some(meta) => meta,
        // Servers may describe the page on the listing instead of on the content.
        None => {
            let listed = client.list_resources().await.unwrap_or_default();
            let entry = listed.into_iter().find(|entry| entry.uri == uri);
            entry
                .and_then(|entry| ui(entry.meta))
                .unwrap_or_else(|| json!({}))
        }
    };
    let meta = McpAppMeta::parse(meta).unwrap_or_default();
    let app = McpApp {
        csp: meta.csp,
        permissions: meta.permissions,
        prefers_border: meta.prefers_border,
        html,
        saved: false,
    };
    let mut state = connection.lock();
    if state.is_current(&client)
        && let Some(live) = &mut state.live
    {
        live.apps.insert(uri.to_owned(), app.clone());
    }
    Ok(app)
}

/// A widget calls a tool of its own server. Gives the whole `tools/call` result.
pub fn call_mcp_app_tool(
    connection: &McpConnection,
    name: &str,
    args: Value,
) -> BoxFuture<'static, Result<JsonObject>> {
    let (connection, name) = (connection.clone(), name.to_owned());
    Box::pin(async move { call_app_tool(&connection, &name, args).await })
}

async fn call_app_tool(connection: &McpConnection, name: &str, args: Value) -> Result<JsonObject> {
    let tools = connection.tools();
    let tool = tools
        .iter()
        .map(|tool| &tool.definition)
        .find(|tool| tool.name == name);
    let tool = tool
        .filter(|tool| mcp_app_meta(tool.meta.as_ref()).app)
        .ok_or_else(|| Error::invalid("This widget cannot call that tool"))?;
    if connection.config().shared().read_only {
        let server = connection.id();
        return Err(Error::invalid(format!(
            "MCP server {server} is read-only; tool {name} was blocked before execution"
        )));
    }
    let args = checked_input(tool, args)?;
    let client = connected(connection)?;
    let call = tokio::time::timeout(APP_CALL, client.call_tool(name, args, None, None)).await;
    call.unwrap_or_else(|_| Err(Error::new(codes::TIMEOUT, "Request timed out")))
        .inspect_err(|error| connection.call_failed(&client, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_widget_page_by_its_profile() {
        assert!(is_app_page("text/html;profile=mcp-app"));
        assert!(is_app_page("Text/HTML; charset=utf-8; Profile=\"mcp-app\""));
        assert!(!is_app_page("text/html"));
        assert!(!is_app_page("text/plain;profile=mcp-app"));
    }
}
