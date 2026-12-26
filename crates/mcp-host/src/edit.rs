//! Changes to a saved server.

use fl_base::{Error, Result};
use fl_config::{McpOAuthConfig, McpServerConfig, mcp_destination, parse_mcp_server_config};
use fl_mcp::MCP_REDIRECT;
use fl_proto::mcp::{McpEdit, McpServerDetail};

/// What the window shows of a saved server; values stay here.
pub fn server_detail(id: &str, server: &McpServerConfig) -> McpServerDetail {
    let mut detail = McpServerDetail {
        id: id.to_owned(),
        url: None,
        command: None,
        args: None,
        cwd: None,
        client_id: None,
        client_secret: None,
        redirect: None,
        timeout_ms: server.shared().timeout_ms,
        values: Vec::new(),
    };
    match server {
        McpServerConfig::Stdio(stdio) => {
            detail.command = Some(stdio.command.clone());
            detail.args = Some(stdio.args.clone());
            detail.cwd = stdio.cwd.clone().filter(|cwd| !cwd.is_empty());
            detail.values = stdio.env.keys().cloned().collect();
        }
        McpServerConfig::Http(http) => {
            let oauth = http.oauth.as_ref();
            detail.url = Some(http.url.clone());
            detail.client_id = oauth
                .and_then(|o| o.client_id.clone())
                .filter(|id| !id.is_empty());
            detail.client_secret = Some(
                oauth
                    .and_then(|o| o.client_secret.as_ref())
                    .is_some_and(|s| !s.is_empty()),
            );
            detail.redirect = Some(MCP_REDIRECT.to_owned());
            detail.values = http.headers.keys().cloned().collect();
        }
    }
    detail
}

/// True when the edit moves the server to another app of its sign-in service.
pub fn changes_sign_in_app(server: &McpServerConfig, edit: &McpEdit) -> bool {
    let McpServerConfig::Http(http) = server else {
        return false;
    };
    let oauth = http.oauth.as_ref();
    let id = oauth
        .and_then(|o| o.client_id.as_deref())
        .unwrap_or_default();
    let secret = oauth.and_then(|o| o.client_secret.as_deref());
    edit.client_id.as_deref().is_some_and(|new| new != id)
        || edit
            .client_secret
            .as_ref()
            .is_some_and(|new| new.as_deref() != secret)
}

fn edit_oauth(current: &mut Option<McpOAuthConfig>, edit: &McpEdit) -> Result<()> {
    if edit.client_id.is_none() && edit.client_secret.is_none() {
        return Ok(());
    }
    let mut oauth = current.clone().unwrap_or_default();
    match edit.client_id.as_deref() {
        Some("") => (oauth.client_id, oauth.client_secret) = (None, None),
        Some(id) => oauth.client_id = Some(id.to_owned()),
        None => {}
    }
    match &edit.client_secret {
        Some(None) => oauth.client_secret = None,
        Some(Some(secret)) => {
            if oauth.client_id.as_ref().is_none_or(String::is_empty) {
                return Err(Error::invalid("A client secret needs a client id."));
            }
            oauth.client_secret = Some(secret.clone());
        }
        None => {}
    }
    let kept =
        oauth.client_id.as_ref().is_some_and(|id| !id.is_empty()) || !oauth.scopes.is_empty();
    *current = kept.then_some(oauth);
    Ok(())
}

/// Checks a server as the settings would; a remote one may carry variables there.
fn checked(mut server: McpServerConfig) -> Result<McpServerConfig> {
    let env = match &mut server {
        McpServerConfig::Http(http) => http.env.take(),
        McpServerConfig::Stdio(_) => None,
    };
    let mut parsed = parse_mcp_server_config(serde_json::to_value(&server)?)?;
    if let McpServerConfig::Http(http) = &mut parsed {
        http.env = env;
    }
    Ok(parsed)
}

macro_rules! common {
    ($server:expr, $edit:expr) => {{
        if let Some(name) = &$edit.name {
            $server.name = Some(name.clone()).filter(|name| !name.is_empty());
        }
        if let Some(enabled) = $edit.enabled {
            $server.enabled = enabled;
        }
        if let Some(read_only) = $edit.read_only {
            $server.read_only = Some(read_only);
        }
        if let Some(timeout) = $edit.timeout_ms {
            $server.timeout_ms = timeout;
        }
    }};
}

/// The server with the edit applied, validated. Values not named in the edit stay.
pub fn edit_server(saved: &McpServerConfig, edit: &McpEdit) -> Result<McpServerConfig> {
    let mut server = saved.clone();
    let before = mcp_destination(&server);
    match &mut server {
        McpServerConfig::Http(http) => {
            if let Some(url) = &edit.url {
                http.url = url.clone();
            }
            common!(http, edit);
        }
        McpServerConfig::Stdio(stdio) => {
            if let Some(command) = &edit.command {
                stdio.command = command.clone();
            }
            if let Some(args) = &edit.args {
                stdio.args = args.clone();
            }
            if let Some(cwd) = &edit.cwd {
                stdio.cwd = Some(cwd.clone()).filter(|cwd| !cwd.is_empty());
            }
            common!(stdio, edit);
        }
    }
    let moved = mcp_destination(&server) != before;
    let mut secrets = server.secret_names().to_vec();
    let (record, remote) = match &mut server {
        McpServerConfig::Http(http) => (&mut http.headers, true),
        McpServerConfig::Stdio(stdio) => (&mut stdio.env, false),
    };
    // A new address or command does not receive the old keys.
    if moved {
        for name in secrets.drain(..) {
            record.shift_remove(&name);
        }
    }
    for (name, value) in edit.values.iter().flatten() {
        // Header names ignore case.
        if remote {
            let other =
                |known: &String| known != name && known.to_lowercase() == name.to_lowercase();
            secrets.retain(|known| !(other(known) && record.contains_key(known)));
            record.retain(|known, _| !other(known));
        }
        match value {
            None => {
                record.shift_remove(name);
                secrets.retain(|known| known != name);
            }
            Some(value) => {
                record.insert(name.clone(), value.clone());
                if !secrets.contains(name) {
                    secrets.push(name.clone());
                }
            }
        }
    }
    let secrets = Some(secrets).filter(|secrets| !secrets.is_empty());
    match &mut server {
        McpServerConfig::Http(http) => {
            http.secrets = secrets;
            if moved && let Some(oauth) = &mut http.oauth {
                oauth.client_secret = None;
            }
            edit_oauth(&mut http.oauth, edit)?;
        }
        McpServerConfig::Stdio(stdio) => stdio.secrets = secrets,
    }
    checked(server)
}
