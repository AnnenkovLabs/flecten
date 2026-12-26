//! The sign-ins of remote servers: one client per server, kept while its address stays.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_config::{McpHttpServerConfig, McpServerConfig};
use fl_mcp::{McpElicitationMode, McpOAuthClient};
use fl_proto::mcp::McpServerState;
use serde_json::json;

use crate::runtime::{ExtensionRuntime, locked};
use crate::secrets::McpSecrets;

pub(crate) struct Authorization {
    pub client: McpOAuthClient,
    /// Address, headers and app: a change needs another client.
    signature: String,
    /// The saved sign-in was looked up once.
    looked: bool,
}

fn sends_a_key(server: &McpHttpServerConfig) -> bool {
    server
        .headers
        .keys()
        .any(|name| name.eq_ignore_ascii_case("authorization"))
}

impl ExtensionRuntime {
    fn client(&self, id: &str, server: &McpHttpServerConfig) -> McpOAuthClient {
        let weak = Arc::downgrade(&self.0);
        let owner = id.to_owned();
        let connected = Arc::new(move || -> BoxFuture<'static, Result<()>> {
            match Self::upgrade(&weak) {
                Some(runtime) => Box::pin(runtime.sign_in_changed(owner.clone())),
                None => Box::pin(async { Ok(()) }),
            }
        });
        let store = McpSecrets::new(&self.0.cwd, id, &server.url);
        McpOAuthClient::new(id, server.clone(), Arc::new(store), connected)
    }

    /// Every remote server without a key of its own can be signed in to.
    pub(crate) fn oauth(&self, id: &str, server: &McpHttpServerConfig) -> Option<McpOAuthClient> {
        let mut state = locked(&self.0.state);
        if sends_a_key(server) {
            if let Some(old) = state.authorizations.shift_remove(id) {
                old.client.cancel();
            }
            return None;
        }
        let signature = json!([server.url, server.headers, server.oauth]).to_string();
        if let Some(found) = state.authorizations.get(id) {
            if found.signature == signature {
                return Some(found.client.clone());
            }
            found.client.cancel();
        }
        let client = self.client(id, server);
        let entry = Authorization {
            client: client.clone(),
            signature,
            looked: false,
        };
        state.authorizations.insert(id.to_owned(), entry);
        Some(client)
    }

    pub(crate) fn authorization(&self, id: &str) -> Option<McpOAuthClient> {
        locked(&self.0.state)
            .authorizations
            .get(id)
            .map(|found| found.client.clone())
    }

    pub(crate) fn authorization_clients(&self) -> Vec<McpOAuthClient> {
        locked(&self.0.state)
            .authorizations
            .values()
            .map(|found| found.client.clone())
            .collect()
    }

    /// The sign-in of a saved server, connected or not.
    fn saved_sign_in(&self, id: &str) -> Option<McpOAuthClient> {
        match self.config().mcp.servers.get(id) {
            None => self.authorization(id),
            Some(McpServerConfig::Http(server)) => self.oauth(id, server),
            Some(McpServerConfig::Stdio(_)) => None,
        }
    }

    /// Looks up saved sign-ins once, so servers that are off show them too.
    pub async fn sign_ins(&self) {
        let mut waiting = Vec::new();
        for id in self.config().mcp.servers.keys() {
            let Some(client) = self.saved_sign_in(id) else {
                continue;
            };
            let mut state = locked(&self.0.state);
            if let Some(found) = state.authorizations.get_mut(id)
                && !std::mem::replace(&mut found.looked, true)
            {
                waiting.push(client.look_up());
            }
        }
        // An unreadable store leaves the server shown as not signed in.
        futures_util::future::join_all(waiting).await;
    }

    /// Deletes a saved sign-in without connecting again, for a server that changes or goes.
    pub(crate) async fn forget_sign_in(&self, id: &str) -> Result<()> {
        if let Some(old) = locked(&self.0.state).authorizations.shift_remove(id) {
            old.client.cancel();
        }
        let config = self.config();
        let Some(McpServerConfig::Http(server)) = config.mcp.servers.get(id) else {
            return Ok(());
        };
        // Also for a server that now sends a key and still has an older sign-in saved.
        let store = McpSecrets::new(&self.0.cwd, id, &server.url);
        let nothing = Arc::new(|| -> BoxFuture<'static, Result<()>> { Box::pin(async { Ok(()) }) });
        McpOAuthClient::new(id, server.clone(), Arc::new(store), nothing)
            .forget()
            .await
    }

    pub(crate) async fn sign_out_of(&self, id: &str) -> Result<()> {
        let client = self
            .saved_sign_in(id)
            .ok_or_else(|| Error::invalid("This server has no sign-in."))?;
        client.sign_out().await
    }

    /// A tool call that waited for this sign-in goes on.
    fn answer_sign_ins(&self, id: &str) {
        let ready = self.sessions().iter().any(|mcp| {
            mcp.statuses()
                .iter()
                .any(|s| s.id == id && s.state == McpServerState::Ready)
        });
        if !ready {
            return;
        }
        for request in self.0.elicitation.pending() {
            if request.server == id && request.mode == McpElicitationMode::SignIn {
                // Fails only for an answer of another shape.
                let _ = self
                    .0
                    .elicitation
                    .answer(&request.id, json!({ "action": "accept" }));
            }
        }
    }

    /// Connects one server or all saved ones anew and refreshes the app.
    pub async fn reconnect(&self, id: Option<&str>) -> Result<()> {
        let targets = id.map(|id| self.owners(id)).unwrap_or_default();
        if targets.is_empty() {
            self.trusted_runtime()?.reconnect(id).await?;
        } else {
            for module in targets {
                module.reconnect(id).await?;
            }
        }
        if let Some(id) = id {
            self.answer_sign_ins(id);
        }
        self.app()?.refresh().await
    }

    /// A sign-in that changed reconnects the server, unless it is turned off.
    pub(crate) async fn sign_in_changed(self, id: String) -> Result<()> {
        let saved = self
            .live()
            .is_some_and(|mcp| mcp.statuses().iter().any(|s| s.id == id));
        if saved || !self.owners(&id).is_empty() {
            self.reconnect(Some(&id)).await?;
        }
        Ok(())
    }
}
