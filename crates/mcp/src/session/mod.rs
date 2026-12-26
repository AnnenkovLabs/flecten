//! The MCP servers of one session, kept in step with the settings.

mod entries;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Error, Result, Serializer, task};
use fl_config::McpHttpServerConfig;
use fl_events::mcp_status::McpServerStatus;
use fl_ports::Tool;
use futures_util::future::join_all;
use indexmap::IndexMap;
use serde_json::Value;

use crate::catalog::McpServerCatalogs;
use crate::connection::McpConnection;
use crate::context::McpContextResult;
use crate::elicitation::McpElicitationBroker;
use crate::oauth::TokenProvider;
use crate::prompt::McpInstructions;
use entries::{Entry, Server, State};

/// Saved servers by id, as they stand in the settings or in the manifest of a module.
pub type McpServers = IndexMap<String, Value>;

/// The sign-in of a remote server, or nothing when it has none.
pub type TokenProviders =
    Arc<dyn Fn(&str, &McpHttpServerConfig) -> Option<Arc<dyn TokenProvider>> + Send + Sync>;

#[derive(Clone)]
pub struct McpSessionOptions {
    pub token_provider_for: Option<TokenProviders>,
    /// Questions of the servers go here; without it the session keeps them to itself.
    pub elicitation: Option<McpElicitationBroker>,
    /// False returns while the servers are still connecting; each one appears when it is done.
    pub wait: bool,
    /// Runs after a server changed on its own: it connected, failed or changed its lists.
    pub on_change: Option<Arc<dyn Fn() + Send + Sync>>,
    /// False when nobody can answer a question or sign in during a run.
    pub interactive: bool,
}

impl Default for McpSessionOptions {
    fn default() -> Self {
        Self {
            token_provider_for: None,
            elicitation: None,
            wait: true,
            on_change: None,
            interactive: true,
        }
    }
}

/// A line of the log of a server.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct McpRuntimeLog {
    pub server: String,
    pub message: String,
}

struct Inner {
    cwd: PathBuf,
    options: McpSessionOptions,
    broker: McpElicitationBroker,
    state: Mutex<State>,
    /// `apply` and `reconnect` change the same entries, so they take turns.
    turns: Serializer,
}

/// The running servers. Cloning gives another handle to the same ones; `close` ends them.
#[derive(Clone)]
pub struct McpSessionRuntime(Arc<Inner>);

/// Starts the servers of `servers`; `cwd` is the folder that local ones start from.
pub fn connect_mcp_servers(
    servers: McpServers,
    cwd: &Path,
    options: McpSessionOptions,
) -> BoxFuture<'static, McpSessionRuntime> {
    let wait = options.wait;
    let runtime = McpSessionRuntime(Arc::new(Inner {
        cwd: cwd.to_owned(),
        broker: options.elicitation.clone().unwrap_or_default(),
        options,
        state: Mutex::default(),
        turns: Serializer::new(),
    }));
    Box::pin(async move {
        runtime.apply(servers, wait).await;
        runtime
    })
}

impl McpSessionRuntime {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes a new list of servers. Only those whose connection settings changed connect again;
    /// `wait` waits for their first attempts.
    pub fn apply(&self, servers: McpServers, wait: bool) -> BoxFuture<'static, ()> {
        let runtime = self.clone();
        let work = Box::pin(async move { Ok(runtime.sync(servers).await) });
        let queued = self.0.turns.run("mcp-apply", work, &Abort::new());
        Box::pin(async move {
            let started = queued.await.unwrap_or_default();
            if wait {
                join_all(started).await;
            }
        })
    }

    /// Connects one server or all of them anew, one after another, and gives their states.
    pub fn reconnect(
        &self,
        server: Option<&str>,
    ) -> BoxFuture<'static, Result<Vec<McpServerStatus>>> {
        let (runtime, server) = (self.clone(), server.map(str::to_owned));
        Box::pin(async move {
            // Only the choice takes its turn: a server that hangs must not hold up `apply`.
            let turn = runtime.0.turns.turn(&Abort::new()).await?;
            let targets: Vec<(String, Option<McpConnection>)> = {
                let state = runtime.lock();
                let chosen = state
                    .entries
                    .iter()
                    .filter(|entry| server.as_ref().is_none_or(|id| *id == entry.id));
                chosen
                    .map(|entry| (entry.id.clone(), entry.connection().cloned()))
                    .collect()
            };
            drop(turn);
            if let Some(id) = server.filter(|_| targets.is_empty()) {
                return Err(unknown(&id));
            }
            for connection in targets
                .iter()
                .filter_map(|(_, connection)| connection.as_ref())
            {
                connection.health().reconnect().await?;
            }
            let chosen = |status: &McpServerStatus| targets.iter().any(|(id, _)| *id == status.id);
            Ok(runtime.statuses().into_iter().filter(chosen).collect())
        })
    }

    /// Resolves when every first connection attempt that is running now has ended.
    pub fn settled(&self) -> BoxFuture<'static, ()> {
        let starting: Vec<_> = self
            .lock()
            .entries
            .iter()
            .filter_map(|entry| match &entry.server {
                Server::Connected { first, .. } => Some(first.clone()),
                Server::Invalid(_) => None,
            })
            .collect();
        Box::pin(async move { drop(join_all(starting).await) })
    }

    /// The tools for the model.
    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.lock().exposure.tools.clone()
    }

    pub fn statuses(&self) -> Vec<McpServerStatus> {
        self.lock().entries.iter().map(Entry::status).collect()
    }

    /// What the servers say about their use, with their catalogs.
    pub fn instructions(&self) -> Vec<McpInstructions> {
        self.lock().exposure.instructions.clone()
    }

    pub fn catalogs(&self) -> Vec<McpServerCatalogs> {
        self.lock().exposure.catalogs.clone()
    }

    pub fn connections(&self) -> Vec<McpConnection> {
        self.lock().connections()
    }

    fn connection(&self, server: &str, what: &str) -> Result<McpConnection> {
        let state = self.lock();
        let entry = state
            .entries
            .iter()
            .find(|entry| entry.id == server)
            .ok_or_else(|| unknown(server))?;
        let missing = || Error::invalid(format!("MCP server \"{server}\" does not expose {what}"));
        entry.connection().cloned().ok_or_else(missing)
    }

    /// Reads a resource for a message to the model.
    pub fn attach_resource(
        &self,
        server: &str,
        uri: &str,
    ) -> BoxFuture<'static, Result<McpContextResult>> {
        let (connection, uri) = (self.connection(server, "resources"), uri.to_owned());
        Box::pin(async move { connection?.resource_context(&uri).await })
    }

    /// Fills a prompt for a message to the model; the values of `arguments` are strings.
    pub fn invoke_prompt(
        &self,
        server: &str,
        name: &str,
        arguments: JsonObject,
    ) -> BoxFuture<'static, Result<McpContextResult>> {
        let (connection, name) = (self.connection(server, "prompts"), name.to_owned());
        Box::pin(async move { connection?.prompt_context(&name, arguments).await })
    }

    /// The newest `limit` lines of the logs, server by server.
    pub fn logs(&self, limit: usize) -> Vec<McpRuntimeLog> {
        let mut lines = Vec::new();
        for connection in self.connections() {
            let line = |message| McpRuntimeLog {
                server: connection.id().to_owned(),
                message,
            };
            lines.extend(connection.logs(limit).into_iter().map(line));
        }
        lines.split_off(lines.len().saturating_sub(limit))
    }

    /// Ends every server. The runtime takes no new ones after this.
    pub fn close(&self) -> BoxFuture<'static, ()> {
        let runtime = self.clone();
        let work = Box::pin(async move {
            let entries = {
                let mut state = runtime.lock();
                state.closed = true;
                std::mem::take(&mut state.entries)
            };
            join_all(entries.iter().filter_map(|entry| runtime.remove(entry))).await;
            if runtime.0.options.elicitation.is_none() {
                runtime.0.broker.close();
            }
            Ok(())
        });
        let closing = task::detached("mcp-session-close", work);
        Box::pin(async move { closing.await.unwrap_or_default() })
    }
}

fn unknown(server: &str) -> Error {
    Error::invalid(format!("Unknown MCP server \"{server}\""))
}
