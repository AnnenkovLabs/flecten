//! Opening and closing the connection of a server.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use fl_base::{Abort, BoxFuture, Error, Result, task};
use fl_config::McpServerConfig;
use fl_events::mcp_status::{McpOAuthConsent, McpServerState, TokenStorage};
use fl_proto::mcp::McpProblemKind;
use serde_json::Value;

use crate::catalog::Catalogs;
use crate::client::{self, Client, ClientEvents, Opening, ServerList};
use crate::connection::{ConnectionParts, Inner, Live, McpConnection};
use crate::elicitation::{ELICITATION_WAIT, McpElicitationBroker};
use crate::health::{HealthOptions, McpHealth};
use crate::icon::{mcp_saved_icon, mcp_site_icon, server_icon};
use crate::oauth::McpChallenge;
use crate::problem::{Failure, mcp_problem, mcp_retries};
use crate::question::{McpElicitationAction, McpElicitationResponse};

/// Hears a server for its connection, which may be gone already.
struct Events {
    connection: Weak<Inner>,
    server: String,
    broker: McpElicitationBroker,
}

impl ClientEvents for Events {
    fn list_changed(&self, list: ServerList) {
        let Some(connection) = self.connection.upgrade().map(McpConnection) else {
            return;
        };
        if list == ServerList::Tools {
            return connection.refresh_tools();
        }
        if let Some(live) = &mut connection.lock().live {
            let catalogs = live.catalogs.clone().unwrap_or_default();
            if list == ServerList::Resources {
                live.apps.clear();
                catalogs.invalidate_resources();
            } else {
                catalogs.invalidate_prompts();
            }
        }
        connection.refresh_catalogs();
    }

    fn elicit(&self, params: Value) -> BoxFuture<'static, McpElicitationResponse> {
        // The question ends with the future, so only its own time limit is left to watch.
        let answer = self
            .broker
            .request(&self.server, params, &Abort::timeout(ELICITATION_WAIT));
        Box::pin(async move {
            answer
                .await
                .unwrap_or_else(|_| McpElicitationResponse::new(McpElicitationAction::Decline))
        })
    }
}

impl McpConnection {
    /// Starts connecting. The future gives nothing and resolves when the first attempt has ended.
    pub(crate) fn connect(parts: ConnectionParts) -> (Self, BoxFuture<'static, ()>) {
        let connection = Self::new(parts);
        connection.lock().status.oauth = connection.consent();
        let [opener, watcher, judge] = [connection.weak(), connection.weak(), connection.weak()];
        let health = McpHealth::new(HealthOptions {
            connect: Box::new(move |_| {
                let connection = opener.upgrade().map(Self);
                Box::pin(async move { connection.ok_or_else(Error::cancelled)?.open().await })
            }),
            on_change: Box::new(move |snapshot| {
                let Some(connection) = watcher.upgrade().map(Self) else {
                    return;
                };
                connection.apply_health(&snapshot);
                if !matches!(
                    snapshot.state,
                    McpServerState::Connecting | McpServerState::Closed
                ) {
                    (connection.0.changed)();
                }
            }),
            should_retry: Box::new(move |error, connected_before| {
                let Some(connection) = judge.upgrade().map(Self) else {
                    return false;
                };
                let config = connection.config();
                // A local server that never started is not restarted on a timer.
                (config.is_http() || connected_before)
                    && mcp_retries(mcp_problem(error, &config, None).kind)
            }),
        });
        let first = connection.0.health.get_or_init(|| health).reconnect();
        let ready = Box::pin(async move { first.await.unwrap_or_default() });
        (connection, ready)
    }

    pub(crate) fn health(&self) -> &McpHealth {
        self.0
            .health
            .get()
            .expect("set before the connection is given out")
    }

    fn consent(&self) -> Option<McpOAuthConsent> {
        let McpServerConfig::Http(http) = &*self.config() else {
            return None;
        };
        let oauth = http.oauth.as_ref()?;
        Some(McpOAuthConsent {
            server: self.id().to_owned(),
            url: http.url.clone(),
            scopes: oauth.scopes.clone(),
            client_id: oauth.client_id.clone(),
            token_storage: TokenStorage::SecureStore,
        })
    }

    /// Forgets a client that no longer works, so the next call or retry opens a new one.
    fn release(&self) -> Option<Arc<Client>> {
        self.lock().live.take().map(|live| live.client)
    }

    /// Ends the connection for good.
    pub(crate) async fn close(&self) {
        self.health().close();
        self.lock().closed = true;
        if let Some(client) = self.release() {
            client.close().await;
        }
    }

    /// Gives up `client`, unless another one took its place.
    pub(crate) fn lose(&self, client: &Arc<Client>, reason: Error) {
        let mut state = self.lock();
        if state.closed || !state.is_current(client) {
            return;
        }
        state.live = None;
        drop(state);
        task::spawn("mcp-close", Box::pin(client.close()));
        self.health().mark_degraded(reason);
    }

    /// A call that shows that the connection or the sign-in is gone updates the state at once.
    pub(crate) fn call_failed(&self, client: &Arc<Client>, error: &Error) {
        let config = self.config();
        let kind = mcp_problem(error, &config, None).kind;
        if let (Some(Failure::InsufficientScope(scope)), Some(provider)) =
            (Failure::of(error), &self.0.provider)
        {
            // The next sign-in has to ask for what was missing.
            provider.challenge(McpChallenge {
                scope: scope.clone(),
                resource_metadata: None,
            });
        }
        if matches!(kind, McpProblemKind::SignIn | McpProblemKind::KeyRejected) {
            // A plain 403 can be about one tool only.
            if error.status() != Some(403) {
                self.lose(client, error.clone());
            }
            return;
        }
        // 404 on an open connection means that the server forgot the session.
        let expired = error.status() == Some(404);
        if config.is_http() && (expired || kind == McpProblemKind::Unreachable) {
            self.lose(client, Failure::Closed.error(error.message.clone()));
        }
    }

    fn show_icon(&self, icon: Option<String>, replace: bool) {
        let mut state = self.lock();
        if icon.is_none() || icon == state.icon || (!replace && state.icon.is_some()) {
            return;
        }
        state.icon = icon;
        drop(state);
        (self.0.changed)();
    }

    /// Loads a picture before connecting, so a server that waits for a sign-in has one too.
    fn load_saved_icon(&self, config: &McpServerConfig) {
        let site = match config {
            McpServerConfig::Http(http) => mcp_site_icon(&http.url),
            McpServerConfig::Stdio(_) => None,
        };
        let Some(source) = config.shared().icon.map(str::to_owned).or(site) else {
            return;
        };
        if self.lock().icon.is_some() {
            return;
        }
        let connection = self.weak();
        task::spawn(
            "mcp-icon",
            Box::pin(async move {
                let icon = mcp_saved_icon(&source).await;
                if let Some(connection) = connection.upgrade() {
                    Self(connection).show_icon(icon, false);
                }
            }),
        );
    }

    async fn open(self) -> Result<()> {
        if let Some(client) = self.release() {
            client.close().await;
        }
        self.lock().stderr = None;
        let config = self.config();
        self.load_saved_icon(&config);
        let (logger, writer) = (self.weak(), self.weak());
        let client = Arc::new(
            client::open(Opening {
                config: &config,
                cwd: &self.0.cwd,
                provider: self.0.provider.clone(),
                interactive: self.0.interactive,
                events: Arc::new(Events {
                    connection: self.weak(),
                    server: self.id().to_owned(),
                    broker: self.0.broker.clone(),
                }),
                report: Arc::new(move |text| {
                    if let Some(connection) = logger.upgrade() {
                        Self(connection).log(text);
                    }
                }),
                on_stderr: Arc::new(move |text| {
                    if let Some(connection) = writer.upgrade() {
                        Self(connection).lock().stderr = Some(text);
                    }
                }),
            })
            .await?,
        );
        if let Err(error) = self.load(&client).await {
            self.release();
            client.close().await;
            return Err(error);
        }
        let connection = self.weak();
        task::spawn(
            "mcp-server-icon",
            Box::pin(async move {
                let icons = client
                    .server()
                    .map(|server| server.icons)
                    .unwrap_or_default();
                drop(client);
                let icon = server_icon(&icons).await;
                if let Some(connection) = connection.upgrade() {
                    Self(connection).show_icon(icon, true);
                }
            }),
        );
        Ok(())
    }

    /// Takes a new client in and reads what the server offers.
    async fn load(&self, client: &Arc<Client>) -> Result<()> {
        let catalogs = client.has_resources() || client.has_prompts();
        {
            let mut state = self.lock();
            if state.closed {
                return Err(Error::cancelled());
            }
            state.live = Some(Live {
                client: client.clone(),
                catalogs: catalogs.then(Arc::<Catalogs>::default),
                apps: HashMap::new(),
            });
            state.status.protocol = client.protocol();
            state.server = client.server();
        }
        // Written by the process while connecting.
        let stderr = self.lock().stderr.clone();
        if let Some(stderr) = stderr {
            self.log(stderr.trim());
        }
        self.watch(client);
        self.load_tools(client).await?;
        self.load_catalogs(client).await;
        Ok(())
    }

    /// A connection that ends by itself is opened again.
    fn watch(&self, client: &Arc<Client>) {
        let (connection, watched) = (self.weak(), Arc::downgrade(client));
        let ended = client.ended();
        let text = match &*self.config() {
            McpServerConfig::Http(_) => "Connection closed",
            McpServerConfig::Stdio(_) => "MCP stdio server process closed",
        };
        task::spawn(
            "mcp-watch",
            Box::pin(async move {
                ended.await;
                if let (Some(connection), Some(client)) = (connection.upgrade(), watched.upgrade())
                {
                    Self(connection).lose(&client, Failure::Closed.error(text));
                }
            }),
        );
    }
}
