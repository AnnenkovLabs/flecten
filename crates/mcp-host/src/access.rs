//! Which tools of a server are off and how the others are approved.

use std::collections::HashSet;

use fl_base::{Error, Result};
use fl_config::{HarnessConfig, McpServerConfig};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_mcp::is_tool_rule;
use fl_proto::mcp::McpAccess;

/// Sets which tools of a server are off and how the others are approved.
pub(crate) fn set_access(
    config: &mut HarnessConfig,
    id: &str,
    tools: &[String],
    called: &[String],
    access: McpAccess,
) -> Result<()> {
    let server = config.mcp.servers.get_mut(id);
    let server = server.ok_or_else(|| Error::invalid(format!("Unknown MCP server \"{id}\"")))?;
    let (off_tools, allow_tools) = match server {
        McpServerConfig::Http(http) => (&mut http.off_tools, &mut http.allow_tools),
        McpServerConfig::Stdio(stdio) => (&mut stdio.off_tools, &mut stdio.allow_tools),
    };
    let mut off = off_tools.take().unwrap_or_default();
    let mut seen = HashSet::new();
    off.retain(|tool| seen.insert(tool.clone()));
    for tool in tools {
        if access != McpAccess::Off {
            off.retain(|known| known != tool);
        } else if seen.insert(tool.clone()) {
            off.push(tool.clone());
        }
    }
    *off_tools = Some(off).filter(|off| !off.is_empty());
    if let Some(allowed) = allow_tools.as_mut().filter(|allowed| !allowed.is_empty()) {
        let rest: Vec<String> = allowed
            .iter()
            .filter(|tool| !tools.contains(tool))
            .cloned()
            .collect();
        // An emptied list would allow every tool.
        if access != McpAccess::Off {
            *allowed = rest.into_iter().chain(tools.iter().cloned()).collect();
        } else if !rest.is_empty() {
            *allowed = rest;
        }
    }
    let policy = match access {
        McpAccess::Off => return Ok(()),
        McpAccess::Default => None,
        McpAccess::Allow => Some(PermissionPolicy::Allow),
        McpAccess::Ask => Some(PermissionPolicy::Ask),
    };
    let rules = &mut config.permissions.rules;
    rules.retain(|rule| !called.iter().any(|tool| is_tool_rule(rule, tool)));
    if let Some(policy) = policy {
        rules.extend(called.iter().map(|tool| PermissionRule {
            tool: Some(tool.clone()),
            ..PermissionRule::new(PermissionAction::Mcp, policy)
        }));
    }
    Ok(())
}
