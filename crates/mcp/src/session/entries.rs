//! The servers that run now, and how a new list of settings changes them.

use std::sync::Arc;

use fl_base::{BoxFuture, Result, task};
use fl_config::McpServerConfig;
use fl_events::mcp_status::{McpServerState, McpServerStatus};
use futures_util::FutureExt;
use futures_util::future::{Shared, join_all};
use indexmap::IndexMap;
use serde_json::Value;

use super::{McpServers, McpSessionRuntime};
use crate::connection::{ConnectionParts, McpConnection, parse_session_config};
use crate::exposure::{Exposure, expose};
use crate::problem::invalid_config_problem;

pub(super) enum Server {
    Connected {
        connection: McpConnection,
        first: Shared<BoxFuture<'static, ()>>,
    },
    /// The settings do not pass the schema.
    Invalid(Box<McpServerStatus>),
}

pub(super) struct Entry {
    pub id: String,
    /// The settings that the connection was made from, to see whether they changed.
    key: Value,
    pub server: Server,
}

impl Entry {
    pub fn connection(&self) -> Option<&McpConnection> {
        match &self.server {
            Server::Connected { connection, .. } => Some(connection),
            Server::Invalid(_) => None,
        }
    }

    pub fn status(&self) -> McpServerStatus {
        match &self.server {
            Server::Connected { connection, .. } => connection.status(),
            Server::Invalid(status) => (**status).clone(),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub closed: bool,
    pub entries: Vec<Entry>,
    pub exposure: Exposure,
}

impl State {
    pub fn connections(&self) -> Vec<McpConnection> {
        self.entries
            .iter()
            .filter_map(Entry::connection)
            .cloned()
            .collect()
    }

    pub fn rebuild(&mut self) {
        if !self.closed {
            self.exposure = expose(&self.connections());
        }
    }
}

/// The settings without those that change what the model sees and not the connection.
fn connection_key(config: &McpServerConfig) -> Result<Value> {
    let mut key = serde_json::to_value(config)?;
    if let Value::Object(fields) = &mut key {
        for name in [
            "allowTools",
            "offTools",
            "readOnly",
            "contextTokens",
            "name",
        ] {
            fields.shift_remove(name);
        }
    }
    Ok(key)
}

impl McpSessionRuntime {
    /// Brings the entries in line with `servers` and gives the first attempts that it started.
    pub(super) async fn sync(&self, servers: McpServers) -> Vec<Shared<BoxFuture<'static, ()>>> {
        let mut started = Vec::new();
        let mut closing = Vec::new();
        {
            // Held to the end, so a server that is done at once waits for the new list.
            let mut state = self.lock();
            if state.closed {
                return started;
            }
            let old = std::mem::take(&mut state.entries);
            let mut old: IndexMap<String, Entry> = old
                .into_iter()
                .map(|entry| (entry.id.clone(), entry))
                .collect();
            for (id, input) in servers {
                let parsed = parse_session_config(input.clone())
                    .and_then(|config| Ok((connection_key(&config)?, config)));
                if matches!(&parsed, Ok((_, config)) if !config.enabled()) {
                    continue;
                }
                let key = parsed.as_ref().map_or(&input, |(key, _)| key);
                if old.get(&id).is_some_and(|entry| entry.key == *key) {
                    let Some(entry) = old.shift_remove(&id) else {
                        continue;
                    };
                    if let (Some(connection), Ok((_, config))) = (entry.connection(), parsed) {
                        connection.set_config(config);
                    }
                    state.entries.push(entry);
                    continue;
                }
                closing.extend(old.shift_remove(&id).and_then(|entry| self.remove(&entry)));
                let (key, server) = match parsed {
                    Ok((key, config)) => {
                        let (connection, first) = self.start(&id, config);
                        started.push(first.clone());
                        (key, Server::Connected { connection, first })
                    }
                    Err(error) => {
                        let mut status = McpServerStatus::new(&id, McpServerState::Failed);
                        let problem = invalid_config_problem(&error);
                        status.error = Some(problem.detail.clone());
                        status.problem = Some(problem);
                        (input, Server::Invalid(Box::new(status)))
                    }
                };
                state.entries.push(Entry { id, key, server });
            }
            closing.extend(old.values().filter_map(|entry| self.remove(entry)));
            state.rebuild();
        }
        join_all(closing).await;
        started
    }

    fn start(
        &self,
        id: &str,
        config: McpServerConfig,
    ) -> (McpConnection, Shared<BoxFuture<'static, ()>>) {
        let provider = match (&config, &self.0.options.token_provider_for) {
            (McpServerConfig::Http(http), Some(provider_for)) => provider_for(id, http),
            _ => None,
        };
        let runtime = Arc::downgrade(&self.0);
        let on_change = self.0.options.on_change.clone();
        let (connection, first) = McpConnection::connect(ConnectionParts {
            id: id.to_owned(),
            config,
            cwd: self.0.cwd.clone(),
            provider,
            broker: self.0.broker.clone(),
            interactive: self.0.options.interactive,
            changed: Box::new(move || {
                let Some(runtime) = runtime.upgrade().map(Self) else {
                    return;
                };
                runtime.lock().rebuild();
                if let Some(on_change) = &on_change {
                    on_change();
                }
            }),
        });
        (connection, first.shared())
    }

    /// Ends a server. It goes on when the result is dropped.
    pub(super) fn remove(&self, entry: &Entry) -> Option<tokio::task::JoinHandle<()>> {
        self.0.broker.cancel_server(&entry.id);
        let connection = entry.connection()?.clone();
        Some(task::spawn(
            "mcp-close",
            Box::pin(async move { connection.close().await }),
        ))
    }
}
