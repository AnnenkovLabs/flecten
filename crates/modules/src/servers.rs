//! The servers that a module brings.

use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, Error, Result, js, paths};
use fl_config::{McpServerConfig, parse_mcp_server_config};
use fl_events::mcp_status::McpServerState;
use fl_ports::ModuleServers;
use serde_json::json;

use crate::catalog::CatalogModule;
use crate::generation::GenerationHost;
use crate::manifest::RUNTIME_SERVER;

/// Starts the servers of a module and waits until each of them is ready or needs a sign-in.
pub(crate) async fn start_servers(
    host: &GenerationHost<'_>,
    module: &CatalogModule,
    root: &Path,
    signal: &Abort,
) -> Result<Arc<dyn ModuleServers>> {
    signal.check()?;
    let configured = servers(host.cwd, module, root)?;
    let name = &module.package.manifest.name;
    let servers = host.servers.connect(configured, host.cwd, name).await?;
    let statuses = servers.statuses();
    let failed = statuses
        .iter()
        .filter(|status| status.state != McpServerState::Ready && status.oauth.is_none());
    let failed: Vec<String> = failed
        .map(|status| {
            let why = status.error.as_deref().unwrap_or(status.state.as_str());
            format!("{}: {why}", status.id)
        })
        .collect();
    let checked = match failed.is_empty() {
        true => signal.check(),
        false => Err(Error::invalid(failed.join("; "))),
    };
    if let Err(error) = checked {
        servers.close().await;
        return Err(error);
    }
    Ok(servers)
}

/// The servers of a module by the ids the session knows them under.
fn servers(
    cwd: &Path,
    module: &CatalogModule,
    root: &Path,
) -> Result<Vec<(String, McpServerConfig)>> {
    let manifest = &module.package.manifest;
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut servers = Vec::new();
    for (id, server) in &manifest.mcp.servers {
        let mut server = server.0.clone();
        if let McpServerConfig::Stdio(stdio) = &mut server {
            let folder = match stdio.cwd.as_deref().filter(|folder| !folder.is_empty()) {
                Some(folder) => paths::resolve_from(root, Path::new(folder)),
                None => root.to_owned(),
            };
            if !folder.starts_with(root) {
                return Err(Error::invalid("Module path escapes its directory"));
            }
            stdio.cwd = Some(text(&folder));
            stdio.env.insert("FLECTEN_MODULE_ROOT".into(), text(root));
            stdio.env.insert("FLECTEN_WORKSPACE".into(), text(cwd));
        }
        servers.push((id.clone(), server));
    }
    if let Some(runtime) = &manifest.runtime {
        let command = js::module_host_command(&root.join(&runtime.entry))?;
        let server = parse_mcp_server_config(json!({
            "command": text(&command.program),
            "args": command.args,
            "cwd": text(root),
            "env": {
                "FLECTEN_WORKSPACE": text(cwd),
                "FLECTEN_MODULE_ROOT": text(root),
                "FLECTEN_MODULE_NAME": manifest.name,
                "FLECTEN_MODULE_VERSION": manifest.version,
            },
        }))?;
        servers.push((RUNTIME_SERVER.into(), server));
    }
    let named = servers
        .into_iter()
        .map(|(id, server)| (format!("module_{}__{id}", manifest.name), server));
    Ok(named.collect())
}
