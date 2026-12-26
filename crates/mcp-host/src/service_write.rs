//! The commands that change the saved servers. Every write goes through `ConfigHost::commit`.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Error, Result};
use fl_config::{McpServerConfig, mcp_secret_name, parse_mcp_server_config};
use fl_events::approval::PermissionAction;
use fl_mcp::remove_app_copies;
use fl_ports::ConfigChange;
use fl_proto::mcp::{McpAccess, McpDraft, McpEdit, McpHostApp, mcp_tool_name};
use indexmap::IndexMap;
use serde_json::Value;

use crate::access::set_access;
use crate::edit::{changes_sign_in_app, edit_server};
use crate::service::{McpService, mcp_data_folder};
use crate::setup::{draft_id, fill_draft};

/// Every value of an imported server is treated as a key: it was one somewhere else.
fn imported(mut server: McpServerConfig) -> McpServerConfig {
    let (names, secrets) = match &mut server {
        McpServerConfig::Http(http) => (&http.headers, &mut http.secrets),
        McpServerConfig::Stdio(stdio) => (&stdio.env, &mut stdio.secrets),
    };
    if !names.is_empty() {
        let secrets = secrets.get_or_insert_default();
        for name in names.keys() {
            if !secrets.contains(name) {
                secrets.push(name.clone());
            }
        }
    }
    server
}

fn complete(draft: &McpDraft) -> bool {
    draft
        .fields
        .iter()
        .all(|field| !field.required || field.value.as_ref().is_some_and(|v| !v.is_empty()))
}

fn without_secrets(mut draft: McpDraft) -> McpDraft {
    for field in draft.fields.iter_mut().filter(|field| field.secret) {
        field.value = None;
    }
    draft
}

fn filled(draft: &McpDraft, values: &IndexMap<String, String>) -> Result<McpServerConfig> {
    parse_mcp_server_config(fill_draft(draft, values)?)
}

impl McpService {
    async fn commit(&self, change: ConfigChange, clear_secrets: Vec<String>) -> Result<()> {
        self.runtime.app()?.commit(change, clear_secrets).await
    }

    /// Saves new servers under free ids and returns the ids.
    async fn save(&self, servers: Vec<(String, McpServerConfig)>) -> Result<Vec<String>> {
        if servers.is_empty() {
            return Ok(Vec::new());
        }
        let ids = Arc::new(Mutex::new(Vec::new()));
        let saved = ids.clone();
        let change: ConfigChange = Box::new(move |config| {
            let mut next = config.clone();
            for (id, server) in servers {
                let taken = next.mcp.servers.keys().cloned().collect();
                let free = draft_id(&id, &taken);
                next.mcp.servers.insert(free.clone(), server);
                saved
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(free);
            }
            Ok(next)
        });
        self.commit(change, Vec::new()).await?;
        let ids = std::mem::take(&mut *ids.lock().unwrap_or_else(PoisonError::into_inner));
        Ok(ids)
    }

    /// Adds the chosen servers of another program; those that miss a value come back as drafts.
    pub async fn import(
        &self,
        app: McpHostApp,
        chosen: &[String],
    ) -> Result<(Vec<String>, Vec<McpDraft>)> {
        self.runtime.require_trust()?;
        let listed = self
            .scan()
            .await?
            .into_iter()
            .find(|found| found.app == app);
        let picked = listed
            .map(|found| found.servers)
            .unwrap_or_default()
            .into_iter()
            .filter(|draft| chosen.contains(&draft.id) && self.added_as(draft).is_none());
        let (mut ready, mut waiting) = (Vec::new(), Vec::new());
        for draft in picked {
            if complete(&draft) {
                // One server that the settings refuse does not keep the others out.
                if let Ok(server) = filled(&draft, &IndexMap::new()) {
                    ready.push((draft.id, imported(server)));
                }
            } else {
                self.runtime
                    .drafts()
                    .insert(draft.id.clone(), draft.clone());
                waiting.push(without_secrets(draft));
            }
        }
        Ok((self.save(ready).await?, waiting))
    }

    pub async fn add(
        &self,
        draft: McpDraft,
        mut values: IndexMap<String, String>,
    ) -> Result<String> {
        self.runtime.require_trust()?;
        // Values kept from an import fill in only for exactly the server they were read with.
        let kept = self
            .runtime
            .drafts()
            .get(&draft.id)
            .filter(|kept| kept.server == draft.server)
            .cloned();
        if let Some(kept) = &kept {
            values.retain(|_, value| !value.is_empty());
            for field in &kept.fields {
                if let Some(value) = field.value.as_ref().filter(|value| !value.is_empty()) {
                    values
                        .entry(field.key.clone())
                        .or_insert_with(|| value.clone());
                }
            }
        }
        let server = filled(&draft, &values)?;
        let server = if kept.is_some() {
            imported(server)
        } else {
            server
        };
        let id = self.save(vec![(draft.id.clone(), server)]).await?;
        if kept.is_some() {
            self.runtime.drafts().shift_remove(&draft.id);
        }
        Ok(id.into_iter().next().unwrap_or_default())
    }

    pub async fn edit(&self, id: &str, edit: McpEdit) -> Result<Value> {
        self.runtime.require_trust()?;
        let before = self.saved(id)?;
        let after = edit_server(&before, &edit)?;
        // Tokens and the registration belong to the old app.
        if changes_sign_in_app(&before, &edit) {
            self.runtime.forget_sign_in(id).await?;
        }
        let secret = matches!(&after, McpServerConfig::Http(http)
            if http.oauth.as_ref().and_then(|o| o.client_secret.as_ref()).is_some());
        let clear = if after.secret_names().is_empty() && !secret {
            vec![mcp_secret_name(id)]
        } else {
            Vec::new()
        };
        let owner = id.to_owned();
        let change: ConfigChange = Box::new(move |config| {
            let mut next = config.clone();
            let saved = next.mcp.servers.get_mut(&owner);
            let saved =
                saved.ok_or_else(|| Error::invalid(format!("Unknown MCP server \"{owner}\"")))?;
            *saved = edit_server(saved, &edit)?;
            Ok(next)
        });
        self.commit(change, clear).await?;
        self.status().await
    }

    pub async fn remove(&self, id: &str) -> Result<Value> {
        self.saved(id)?;
        let status = self.runtime.status()?;
        let views = status["servers"].as_array().into_iter().flatten();
        let tools: HashSet<String> = views
            .filter(|server| server["id"] == id)
            .flat_map(|server| server["tools"].as_array().into_iter().flatten())
            .filter_map(|tool| tool["id"].as_str().map(str::to_owned))
            .collect();
        // A tool name is `mcp_<server>_<tool>`; the longest server prefix owns it.
        let prefix = mcp_tool_name(id, "");
        let longer: Vec<String> = self
            .runtime
            .config()
            .mcp
            .servers
            .keys()
            .map(|other| mcp_tool_name(other, ""))
            .filter(|other| other.len() > prefix.len())
            .collect();
        self.runtime.forget_sign_in(id).await?;
        let owner = id.to_owned();
        let change: ConfigChange = Box::new(move |config| {
            let owned = |tool: &str| {
                tools.contains(tool)
                    || (tool.starts_with(&prefix) && !longer.iter().any(|o| tool.starts_with(o)))
            };
            let mut next = config.clone();
            next.mcp.servers.shift_remove(&owner);
            next.permissions.rules.retain(|rule| {
                !(rule.action == PermissionAction::Mcp && rule.tool.as_deref().is_some_and(owned))
            });
            Ok(next)
        });
        self.commit(change, vec![mcp_secret_name(id)]).await?;
        remove_app_copies(&mcp_data_folder(self.runtime.cwd()), id).await?;
        self.status().await
    }

    pub async fn access(&self, id: &str, tools: Vec<String>, access: McpAccess) -> Result<Value> {
        self.saved(id)?;
        let status = self.runtime.status()?;
        let view = status["servers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|server| server["id"] == id);
        let called: Vec<String> = tools
            .iter()
            .map(|name| {
                let listed = view.and_then(|view| view["tools"].as_array());
                let found =
                    listed.and_then(|all| all.iter().find(|tool| tool["name"] == name.as_str()));
                let model = found
                    .and_then(|tool| tool["id"].as_str())
                    .map(str::to_owned);
                model.unwrap_or_else(|| mcp_tool_name(id, name))
            })
            .collect();
        let owner = id.to_owned();
        let change: ConfigChange = Box::new(move |config| {
            let mut next = config.clone();
            set_access(&mut next, &owner, &tools, &called, access)?;
            Ok(next)
        });
        self.commit(change, Vec::new()).await?;
        self.status().await
    }

    pub async fn reconnect(&self, id: Option<&str>) -> Result<Value> {
        self.runtime.reconnect(id).await?;
        self.status().await
    }

    pub async fn start_sign_in(&self, id: &str) -> Result<Value> {
        self.runtime.sign_ins().await;
        let client = self.runtime.authorization(id);
        let client = client
            .ok_or_else(|| Error::invalid("Save the OAuth HTTP server before signing in."))?;
        Ok(serde_json::to_value(client.start().await?)?)
    }

    pub fn cancel_sign_in(&self, id: &str) {
        if let Some(client) = self.runtime.authorization(id) {
            client.cancel();
        }
    }

    pub async fn sign_out(&self, id: &str) -> Result<Value> {
        self.runtime.sign_out_of(id).await?;
        self.status().await
    }
}
