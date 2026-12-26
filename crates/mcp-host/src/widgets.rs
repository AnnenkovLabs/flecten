//! Widgets of MCP tools: their pages, calls and reads.

use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use fl_mcp::{
    McpConnection, call_mcp_app_tool, read_app_copy, read_mcp_app, read_mcp_resource, rule_access,
    save_app_copy, tool_excluded,
};
use fl_proto::mcp::{McpAccess, McpApp};
use serde_json::Value;

use crate::service::{McpService, mcp_data_folder};

fn not_connected(server: &str) -> Error {
    Error::invalid(format!("MCP server {server} is not connected"))
}

impl McpService {
    fn connection(&self, server: &str) -> Result<McpConnection> {
        self.runtime
            .connection(server)
            .ok_or_else(|| not_connected(server))
    }

    /// The page of a widget, or the copy kept from the last time.
    pub async fn open_widget(&self, server: &str, uri: &str) -> Result<McpApp> {
        let folder = mcp_data_folder(self.runtime.cwd());
        if let Some(found) = self
            .runtime
            .connection(server)
            .filter(McpConnection::is_connected)
        {
            let app = McpApp {
                saved: false,
                ..read_mcp_app(&found, uri).await?
            };
            save_app_copy(&folder, server, uri, app.clone()).await?;
            return Ok(app);
        }
        let copy = read_app_copy(&folder, server, uri)
            .await
            .ok_or_else(|| not_connected(server))?;
        Ok(McpApp {
            saved: true,
            ..copy
        })
    }

    pub async fn call_widget_tool(
        &self,
        server: &str,
        tool: &str,
        args: Value,
    ) -> Result<JsonObject> {
        let target = self.connection(server)?;
        let name = target
            .tools()
            .into_iter()
            .find(|entry| entry.definition.name == tool)
            .and_then(|entry| entry.name);
        let rules = &self.runtime.config().permissions.rules;
        if tool_excluded(&target.config(), tool)
            || name.is_some_and(|id| rule_access(rules, &id) == McpAccess::Off)
        {
            return Err(Error::invalid("This tool is turned off"));
        }
        call_mcp_app_tool(&target, tool, args).await
    }

    pub async fn read_widget_resource(&self, server: &str, uri: &str) -> Result<JsonObject> {
        read_mcp_resource(&self.connection(server)?, uri).await
    }
}
