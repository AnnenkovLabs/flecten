//! What the model sees of the connected servers.

use std::collections::HashSet;
use std::sync::Arc;

use fl_config::McpServerConfig;
use fl_ports::Tool;
use fl_proto::mcp::{distinct_mcp_tool_name, mcp_tool_name};

use crate::app_meta::mcp_app_meta;
use crate::catalog::McpServerCatalogs;
use crate::catalog_tools::catalog_tools;
use crate::connection::McpConnection;
use crate::prompt::McpInstructions;
use crate::tool::mcp_tool;

/// Hidden from the model by the person's own choice of tools.
pub fn tool_excluded(config: &McpServerConfig, name: &str) -> bool {
    let shared = config.shared();
    not_allowed(config, name) || shared.off_tools.iter().any(|tool| tool == name)
}

fn not_allowed(config: &McpServerConfig, name: &str) -> bool {
    let allowed = config.shared().allow_tools;
    !allowed.is_empty() && !allowed.iter().any(|tool| tool == name)
}

/// Everything of the servers that reaches the model.
#[derive(Clone, Default)]
pub(crate) struct Exposure {
    pub tools: Vec<Arc<dyn Tool>>,
    pub instructions: Vec<McpInstructions>,
    pub catalogs: Vec<McpServerCatalogs>,
}

/// Gives the tools their names, writes the counts into each status and collects the rest.
pub(crate) fn expose(connections: &[McpConnection]) -> Exposure {
    let mut exposure = Exposure::default();
    let mut names = HashSet::new();
    for connection in connections {
        expose_one(connection, &mut names, &mut exposure);
    }
    exposure
}

fn expose_one(connection: &McpConnection, names: &mut HashSet<String>, exposure: &mut Exposure) {
    let server = connection.id();
    let config = connection.config();
    let mut diagnostics = Vec::new();
    let before = exposure.tools.len();
    let (mut filtered, mut off) = (0, 0);
    let mut loaded = connection.tools();
    for tool in &mut loaded {
        let definition = &tool.definition;
        let mut name = mcp_tool_name(server, &definition.name);
        if names.contains(&name) {
            name = distinct_mcp_tool_name(&name, server, &definition.name);
        }
        names.insert(name.clone());
        let exposed = if not_allowed(&config, &definition.name) {
            filtered += 1;
            false
        } else if tool_excluded(&config, &definition.name) {
            off += 1;
            false
        } else {
            mcp_app_meta(definition.meta.as_ref()).model
        };
        if exposed {
            match mcp_tool(connection, definition, &name) {
                Some(tool) => exposure.tools.push(tool),
                None => diagnostics.push(format!(
                    "tool \"{}\" has an invalid or oversized inputSchema; skipped",
                    definition.name
                )),
            }
        }
        tool.name = Some(name);
    }
    if filtered > 0 {
        diagnostics.push(format!("allowTools excluded {filtered} server tools"));
    }
    if off > 0 {
        diagnostics.push(format!("{off} server tools are turned off"));
    }
    if let Some(catalogs) = connection.listed() {
        for tool in catalog_tools(
            connection,
            !catalogs.resources.is_empty(),
            &catalogs.prompts,
        ) {
            let name = &tool.spec().name;
            if names.contains(name) {
                diagnostics.push(format!("tool name collision for \"{name}\"; skipped"));
                continue;
            }
            names.insert(name.clone());
            exposure.tools.push(tool);
        }
        exposure.catalogs.push(catalogs);
    }
    let mut state = connection.lock();
    // Tools that were loaded meanwhile get their names in the pass that follows the load.
    if state.tools.len() == loaded.len()
        && state
            .tools
            .iter()
            .zip(&loaded)
            .all(|(now, then)| Arc::ptr_eq(&now.definition, &then.definition))
    {
        state.tools = loaded;
    }
    state.status.tools = (exposure.tools.len() - before) as u64;
    state.status.read_only = config.shared().read_only.then_some(true);
    state.status.diagnostics = (!diagnostics.is_empty()).then_some(diagnostics);
    let text = state.instructions.clone();
    exposure
        .instructions
        .extend(text.map(|text| McpInstructions {
            server: server.to_owned(),
            text,
        }));
}
