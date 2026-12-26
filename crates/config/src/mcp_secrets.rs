//! Secret values of MCP servers live next to the other keys, never in the settings file.

use fl_base::hash::sha256_hex;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::schema::McpServerConfig;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    version: u64,
    destination: String,
    values: IndexMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    client_secret: Option<String>,
}

/// The secret store's name of a server.
pub fn mcp_secret_name(id: &str) -> String {
    format!("mcp-server.{id}")
}

/// Where the values are sent: a changed address or command must not receive an old key.
pub fn mcp_destination(server: &McpServerConfig) -> String {
    match server {
        McpServerConfig::Http(http) => json!([http.url]),
        McpServerConfig::Stdio(stdio) => {
            json!([
                stdio.command,
                stdio.args,
                stdio.cwd.as_deref().unwrap_or_default()
            ])
        }
    }
    .to_string()
}

fn bound(server: &McpServerConfig) -> String {
    sha256_hex(mcp_destination(server).as_bytes())
}

/// Whether the server may have something in the secret store.
pub fn has_mcp_secrets(server: &McpServerConfig) -> bool {
    let oauth = match server {
        McpServerConfig::Http(http) => http.oauth.as_ref().is_some_and(|o| o.client_id.is_some()),
        McpServerConfig::Stdio(_) => false,
    };
    !server.secret_names().is_empty() || oauth
}

/// Takes the secret values out of a server that is about to be written; returns what to store.
pub fn take_mcp_secrets(server: &mut McpServerConfig) -> Option<String> {
    let destination = bound(server);
    let names = server.secret_names().to_vec();
    let (record, client_secret) = match server {
        McpServerConfig::Http(http) => {
            let secret = http.oauth.as_mut().and_then(|o| o.client_secret.take());
            (&mut http.headers, secret)
        }
        McpServerConfig::Stdio(stdio) => (&mut stdio.env, None),
    };
    let values: IndexMap<String, String> = names
        .into_iter()
        .filter_map(|name| record.shift_remove(&name).map(|value| (name, value)))
        .collect();
    if values.is_empty() && client_secret.is_none() {
        return None;
    }
    serde_json::to_string(&Stored {
        version: 1,
        destination,
        values,
        client_secret,
    })
    .ok()
}

/// Puts stored values back, unless the server now sends them somewhere else.
pub fn restore_mcp_secrets(server: &mut McpServerConfig, stored: Option<&str>) {
    let Some(saved) = stored.and_then(|s| fl_base::json::from_str::<Stored>(s).ok()) else {
        return;
    };
    if saved.version != 1 || saved.destination != bound(server) {
        return;
    }
    let names = server.secret_names().to_vec();
    let record = match server {
        McpServerConfig::Http(http) => {
            if let (Some(oauth), Some(secret)) = (&mut http.oauth, saved.client_secret)
                && !secret.is_empty()
            {
                oauth.client_secret.get_or_insert(secret);
            }
            &mut http.headers
        }
        McpServerConfig::Stdio(stdio) => &mut stdio.env,
    };
    for name in names {
        if let Some(value) = saved.values.get(&name) {
            record.entry(name).or_insert_with(|| value.clone());
        }
    }
}
