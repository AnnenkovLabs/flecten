//! One server of a session: its settings, what it last said, and the open client.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use fl_base::redact::redact;
use fl_base::strings::locale_compare;
use fl_base::{Abort, Error, Result, Serializer, utf16};
use fl_config::{McpServerConfig, parse_mcp_server_config};
use fl_events::mcp_status::{McpServerState, McpServerStatus};
use fl_proto::mcp::McpApp;
use serde_json::Value;

use crate::catalog::{Catalogs, McpServerCatalogs};
use crate::client::Client;
use crate::definition::{McpServerInfo, McpToolDefinition};
use crate::elicitation::McpElicitationBroker;
use crate::health::{HealthSnapshot, McpHealth};
use crate::oauth::TokenProvider;
use crate::problem::mcp_problem;
use crate::prompt::{CATALOG_BUDGET, CatalogEntry, render_catalogs};

const MAX_LOG_LINES: usize = 50;
const MAX_LOG_LINE: usize = 1000;
const STATUS_LOG_LINES: usize = 10;

/// A tool of a server.
#[derive(Debug, Clone)]
pub struct LoadedTool {
    pub definition: Arc<McpToolDefinition>,
    /// Name the model calls, set when the tools are exposed.
    pub name: Option<String>,
}

/// The open client and what was read through it.
pub(crate) struct Live {
    pub client: Arc<Client>,
    pub catalogs: Option<Arc<Catalogs>>,
    /// Widget pages, by address.
    pub apps: HashMap<String, McpApp>,
}

pub(crate) struct State {
    pub config: Arc<McpServerConfig>,
    pub status: McpServerStatus,
    pub tools: Vec<LoadedTool>,
    pub instructions: Option<String>,
    /// What the server says about itself.
    pub server: Option<McpServerInfo>,
    pub icon: Option<String>,
    /// The end of what a local server wrote to its error output.
    pub stderr: Option<String>,
    pub logs: VecDeque<String>,
    pub live: Option<Live>,
    pub closed: bool,
}

impl State {
    pub fn is_current(&self, client: &Arc<Client>) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| Arc::ptr_eq(&live.client, client))
    }

    fn log(&mut self, message: &str) {
        let line = redact(message);
        let line = utf16::head(line.trim_end(), MAX_LOG_LINE);
        if line.is_empty() {
            return;
        }
        self.logs.push_back(line.to_owned());
        if self.logs.len() > MAX_LOG_LINES {
            self.logs.pop_front();
        }
        self.status.logs = Some(last(&self.logs, STATUS_LOG_LINES));
    }
}

fn last(logs: &VecDeque<String>, count: usize) -> Vec<String> {
    logs.iter()
        .skip(logs.len().saturating_sub(count))
        .cloned()
        .collect()
}

pub(crate) struct Inner {
    pub id: String,
    /// Folder that a local server starts from.
    pub cwd: PathBuf,
    pub provider: Option<Arc<dyn TokenProvider>>,
    pub broker: McpElicitationBroker,
    /// Someone can answer a question or sign in.
    pub interactive: bool,
    /// Runs after the server changed on its own.
    pub changed: Box<dyn Fn() + Send + Sync>,
    pub health: OnceLock<McpHealth>,
    state: Mutex<State>,
    tools_stale: AtomicBool,
    tools_refresh: Serializer,
    catalog_refresh: Serializer,
}

/// A server of a running session. Cloning gives another handle to the same connection.
#[derive(Clone)]
pub struct McpConnection(pub(crate) Arc<Inner>);

/// What a connection is made from.
pub(crate) struct ConnectionParts {
    pub id: String,
    pub config: McpServerConfig,
    pub cwd: PathBuf,
    pub provider: Option<Arc<dyn TokenProvider>>,
    pub broker: McpElicitationBroker,
    pub interactive: bool,
    pub changed: Box<dyn Fn() + Send + Sync>,
}

impl McpConnection {
    pub(crate) fn new(parts: ConnectionParts) -> Self {
        let mut status = McpServerStatus::new(&parts.id, McpServerState::Connecting);
        status.read_only = parts.config.shared().read_only.then_some(true);
        let state = State {
            config: Arc::new(parts.config),
            status,
            tools: Vec::new(),
            instructions: None,
            server: None,
            icon: None,
            stderr: None,
            logs: VecDeque::new(),
            live: None,
            closed: false,
        };
        Self(Arc::new(Inner {
            id: parts.id,
            cwd: parts.cwd,
            provider: parts.provider,
            broker: parts.broker,
            interactive: parts.interactive,
            changed: parts.changed,
            health: OnceLock::new(),
            state: Mutex::new(state),
            tools_stale: AtomicBool::new(false),
            tools_refresh: Serializer::new(),
            catalog_refresh: Serializer::new(),
        }))
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn weak(&self) -> Weak<Inner> {
        Arc::downgrade(&self.0)
    }

    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub fn config(&self) -> Arc<McpServerConfig> {
        self.lock().config.clone()
    }

    /// Settings that change what the model sees, not the connection.
    pub(crate) fn set_config(&self, config: McpServerConfig) {
        self.lock().config = Arc::new(config);
    }

    pub fn status(&self) -> McpServerStatus {
        self.lock().status.clone()
    }

    pub fn is_connected(&self) -> bool {
        self.lock().live.is_some()
    }

    pub fn tools(&self) -> Vec<LoadedTool> {
        self.lock().tools.clone()
    }

    /// The name for people: the saved one, else what the server calls itself.
    pub fn name(&self) -> Option<String> {
        let state = self.lock();
        let given = state.config.shared().name.map(str::to_owned);
        let about = state.server.as_ref();
        given.or_else(|| about.map(|about| about.title.as_ref().unwrap_or(&about.name).clone()))
    }

    pub(crate) fn client(&self) -> Option<Arc<Client>> {
        self.lock().live.as_ref().map(|live| live.client.clone())
    }

    pub(crate) fn catalogs(&self) -> Option<Arc<Catalogs>> {
        self.lock().live.as_ref()?.catalogs.clone()
    }

    pub(crate) fn listed(&self) -> Option<McpServerCatalogs> {
        Some(self.catalogs()?.now(self.id()))
    }

    /// The newest `count` lines of the log.
    pub(crate) fn logs(&self, count: usize) -> Vec<String> {
        last(&self.lock().logs, count)
    }

    pub(crate) fn log(&self, message: &str) {
        self.lock().log(message);
    }

    /// Shows a change of the health.
    pub(crate) fn apply_health(&self, snapshot: &HealthSnapshot) {
        let mut state = self.lock();
        state.status.state = snapshot.state;
        state.status.next_retry_at = snapshot.next_retry_at;
        match &snapshot.failure {
            Some(failure) => {
                let problem = mcp_problem(failure, &state.config, state.stderr.as_deref());
                state.status.error = Some(problem.detail.clone());
                state.status.last_error = Some(problem.detail.clone());
                if matches!(
                    snapshot.state,
                    McpServerState::Degraded | McpServerState::Failed
                ) {
                    state.log(&problem.detail);
                }
                state.status.problem = Some(problem);
            }
            None => (state.status.error, state.status.last_error) = (None, None),
        }
        if snapshot.state == McpServerState::Ready {
            state.status.problem = None;
        }
    }

    /// Loads the tools in the order of their names.
    pub(crate) async fn load_tools(&self, client: &Arc<Client>) -> Result<()> {
        let mut tools = client.list_tools().await?;
        tools.sort_by(|left, right| locale_compare(&left.name, &right.name));
        let mut state = self.lock();
        if state.is_current(client) {
            state.status.available = Some(tools.len() as u64);
            let loaded = |tool| LoadedTool {
                definition: Arc::new(tool),
                name: None,
            };
            state.tools = tools.into_iter().map(loaded).collect();
        }
        Ok(())
    }

    /// Loads the lists that are not fresh and renews the text for the model.
    pub(crate) async fn load_catalogs(&self, client: &Arc<Client>) {
        let catalogs = self.catalogs();
        if let Some(catalogs) = &catalogs {
            catalogs.load(client).await;
        }
        let base = client.instructions().unwrap_or_default();
        let mut state = self.lock();
        if !state.is_current(client) {
            return;
        }
        let mut parts = vec![base];
        if let Some(catalogs) = catalogs {
            let now = catalogs.now(self.id());
            let entry = CatalogEntry {
                server: self.id(),
                resources: &now.resources,
                templates: &now.resource_templates,
                prompts: &now.prompts,
            };
            parts.extend(render_catalogs(&[entry], CATALOG_BUDGET));
            let status = &mut state.status;
            status.resources = Some(now.resources.len() as u64);
            status.prompts = Some(now.prompts.len() as u64);
            let templates = now.resource_templates.len() as u64;
            status.resource_templates = Some(templates).filter(|count| *count > 0);
        }
        parts.retain(|part| !part.is_empty());
        state.instructions = (!parts.is_empty()).then(|| parts.join("\n\n"));
    }

    /// Loads the tools again in the background. Notices that arrive meanwhile ask for one more load.
    pub(crate) fn refresh_tools(&self) {
        self.0.tools_stale.store(true, Ordering::SeqCst);
        let connection = self.clone();
        let work = Box::pin(async move {
            let Some(client) = connection.client() else {
                return Ok(());
            };
            if !connection.0.tools_stale.swap(false, Ordering::SeqCst) {
                return Ok(());
            }
            match connection.load_tools(&client).await {
                Ok(()) => (connection.0.changed)(),
                Err(error) => {
                    let text = format!("MCP tools/list_changed refresh failed: {}", error.message);
                    connection.log(&text);
                }
            }
            Ok(())
        });
        // It runs on its own; nobody waits for it.
        drop(self.0.tools_refresh.run("mcp-tools", work, &Abort::new()));
    }

    /// Loads the changed lists again in the background.
    pub(crate) fn refresh_catalogs(&self) {
        let connection = self.clone();
        let work = Box::pin(async move {
            let Some(client) = connection.client() else {
                return Ok(());
            };
            connection.load_catalogs(&client).await;
            (connection.0.changed)();
            Ok(())
        });
        drop(
            self.0
                .catalog_refresh
                .run("mcp-catalogs", work, &Abort::new()),
        );
    }
}

/// Reads a saved server. Variables of a remote one are kept in the settings only.
pub fn parse_session_config(mut input: Value) -> Result<McpServerConfig, Error> {
    if let Value::Object(fields) = &mut input
        && fields.contains_key("url")
    {
        fields.shift_remove("env");
    }
    parse_mcp_server_config(input)
}
