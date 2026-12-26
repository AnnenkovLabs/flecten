//! What lives as long as the workspace: the questions of servers, the servers of modules, and the
//! step that brings a change to the tools and the prompt.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::{BoxFuture, Error, Result, task};
use fl_config::{HarnessConfig, McpServerConfig};
use fl_mcp::{McpConnection, McpElicitationBroker, McpSessionRuntime};
use fl_ports::{ConfigHost, OnDrop, Subscription};
use fl_proto::mcp::McpDraft;
use fl_skills::SkillCards;
use indexmap::IndexMap;
use serde_json::Value;

use crate::app_context::McpAppContexts;
use crate::extensions::AppExtensions;
use crate::setup::ShellReader;
use crate::sign_ins::Authorization;

/// How long a run waits for servers that are still connecting. Nobody sends a second message headless.
const RUN_WAIT: Duration = Duration::from_millis(3000);
const HEADLESS_WAIT: Duration = Duration::from_millis(15_000);
const REFRESH: Duration = Duration::from_millis(200);

/// The app around the extensions of a workspace.
pub trait ExtensionApp: ConfigHost {
    /// The extensions in use now.
    fn extensions(&self) -> AppExtensions;
    /// Rebuilds the tools and the prompt after servers changed.
    fn refresh(&self) -> BoxFuture<'static, Result<()>>;
    /// Whether the current access mode runs an MCP tool without a question.
    fn runs_unasked(&self, tool: &str) -> bool;
    /// Reads the skills again and gives them as `skills.list` shows them.
    fn reload_skills(&self) -> BoxFuture<'static, Result<Value>>;
    fn skill_cards(&self) -> SkillCards;
}

#[derive(Default)]
pub(crate) struct State {
    pub authorizations: IndexMap<String, Authorization>,
    /// Module servers, with the name of the module that brings them.
    modules: Vec<(u64, McpSessionRuntime, String)>,
}

pub(crate) struct Inner {
    pub cwd: PathBuf,
    shell: Arc<dyn ShellReader>,
    pub elicitation: McpElicitationBroker,
    pub contexts: McpAppContexts,
    /// Found servers that wait for a value before they can be added.
    drafts: Mutex<IndexMap<String, McpDraft>>,
    pub state: Mutex<State>,
    app: Mutex<Option<Weak<dyn ExtensionApp>>>,
    pub headless: bool,
    changed_early: AtomicBool,
    closed: AtomicBool,
    refreshing: AtomicBool,
    next_module: AtomicU64,
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The extension runtime of a workspace. Clones share it.
#[derive(Clone)]
pub struct ExtensionRuntime(pub(crate) Arc<Inner>);

impl ExtensionRuntime {
    pub fn new(cwd: &Path, shell: Arc<dyn ShellReader>) -> Self {
        Self(Arc::new(Inner {
            cwd: cwd.to_owned(),
            shell,
            elicitation: McpElicitationBroker::new(),
            contexts: McpAppContexts::default(),
            drafts: Mutex::default(),
            state: Mutex::default(),
            app: Mutex::new(None),
            headless: std::env::var("FLECTEN_CLI_HEADLESS").is_ok_and(|value| value == "1"),
            changed_early: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            refreshing: AtomicBool::new(false),
            next_module: AtomicU64::new(0),
        }))
    }

    pub(crate) fn upgrade(inner: &Weak<Inner>) -> Option<Self> {
        inner.upgrade().map(Self)
    }

    /// Called once the app is built: from now on server changes refresh it.
    pub fn listen(&self, app: Weak<dyn ExtensionApp>) {
        *locked(&self.0.app) = Some(app);
        if self.0.changed_early.swap(false, Ordering::SeqCst) {
            self.changed();
        }
    }

    pub(crate) fn app(&self) -> Result<Arc<dyn ExtensionApp>> {
        let app = locked(&self.0.app).as_ref().and_then(Weak::upgrade);
        app.ok_or_else(|| Error::invalid("The app is still starting."))
    }

    pub(crate) fn config(&self) -> Arc<HarnessConfig> {
        self.app()
            .map_or_else(|_| Arc::default(), |app| app.config())
    }

    pub(crate) fn cwd(&self) -> &Path {
        &self.0.cwd
    }

    pub(crate) fn shell(&self) -> Arc<dyn ShellReader> {
        self.0.shell.clone()
    }

    pub(crate) fn drafts(&self) -> MutexGuard<'_, IndexMap<String, McpDraft>> {
        locked(&self.0.drafts)
    }

    pub fn contexts(&self) -> &McpAppContexts {
        &self.0.contexts
    }

    pub(crate) fn elicitation(&self) -> &McpElicitationBroker {
        &self.0.elicitation
    }

    pub(crate) fn live(&self) -> Option<McpSessionRuntime> {
        self.app().ok()?.extensions().mcp
    }

    pub(crate) fn trusted_runtime(&self) -> Result<McpSessionRuntime> {
        self.live()
            .ok_or_else(|| Error::invalid("Trust this project folder first."))
    }

    /// Fails for a folder that is not trusted.
    pub fn require_trust(&self) -> Result<()> {
        self.trusted_runtime().map(drop)
    }

    pub(crate) fn modules(&self) -> Vec<(McpSessionRuntime, String)> {
        let state = locked(&self.0.state);
        state
            .modules
            .iter()
            .map(|(_, runtime, name)| (runtime.clone(), name.clone()))
            .collect()
    }

    pub(crate) fn sessions(&self) -> Vec<McpSessionRuntime> {
        let modules = self.modules().into_iter().map(|(runtime, _)| runtime);
        self.live().into_iter().chain(modules).collect()
    }

    pub(crate) fn owners(&self, id: &str) -> Vec<McpSessionRuntime> {
        let modules = self.modules().into_iter().map(|(runtime, _)| runtime);
        modules
            .filter(|module| module.statuses().iter().any(|status| status.id == id))
            .collect()
    }

    /// Servers that changed on their own reach the tools and the prompt in one refresh.
    pub(crate) fn changed(&self) {
        if self.app().is_err() {
            self.0.changed_early.store(true, Ordering::SeqCst);
            return;
        }
        if self.0.closed.load(Ordering::SeqCst) || self.0.refreshing.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(&self.0);
        let refresh = Box::pin(async move {
            tokio::time::sleep(REFRESH).await;
            let Some(runtime) = Self::upgrade(&weak) else {
                return;
            };
            runtime.0.refreshing.store(false, Ordering::SeqCst);
            if let Ok(app) = runtime.app()
                && !runtime.0.closed.load(Ordering::SeqCst)
            {
                // The next run refreshes again and reports what is wrong.
                let _ = app.refresh().await;
            }
        });
        task::spawn("mcp-refresh", refresh);
    }

    /// Waits a short while for servers that are still connecting.
    pub async fn settled(&self) {
        let Some(mcp) = self.live() else { return };
        let wait = if self.0.headless {
            HEADLESS_WAIT
        } else {
            RUN_WAIT
        };
        let _ = tokio::time::timeout(wait, mcp.settled()).await;
    }

    /// Shows the servers of a module until the handle is dropped.
    pub(crate) fn add_module(&self, module: McpSessionRuntime, name: &str) -> Subscription {
        let key = self.0.next_module.fetch_add(1, Ordering::SeqCst);
        locked(&self.0.state)
            .modules
            .push((key, module, name.to_owned()));
        let weak = Arc::downgrade(&self.0);
        OnDrop::new(Box::new(move || {
            if let Some(inner) = weak.upgrade() {
                locked(&inner.state)
                    .modules
                    .retain(|(other, ..)| *other != key);
            }
        }))
    }

    pub(crate) fn connection(&self, id: &str) -> Option<McpConnection> {
        let mut connections = self
            .sessions()
            .into_iter()
            .flat_map(|mcp| mcp.connections());
        connections.find(|connection| connection.id() == id)
    }

    /// A running session reconnects only the servers that changed; false when there is none.
    pub async fn apply(&self) -> bool {
        let Some(mcp) = self.live() else { return false };
        let config = self.config();
        let servers = &config.mcp.servers;
        let ids: Vec<String> = locked(&self.0.state)
            .authorizations
            .keys()
            .cloned()
            .collect();
        let module_ids: HashSet<String> = self
            .modules()
            .iter()
            .flat_map(|(module, _)| module.statuses())
            .map(|status| status.id)
            .collect();
        for id in ids {
            let enabled = servers.get(&id).is_some_and(McpServerConfig::enabled);
            if !module_ids.contains(&id)
                && !enabled
                && let Some(client) = self.authorization(&id)
            {
                client.cancel();
            }
        }
        mcp.apply(crate::extensions::session_servers(&config), false)
            .await;
        true
    }

    /// Stops the refresh, the open questions and the sign-ins.
    pub fn close(&self) {
        self.0.closed.store(true, Ordering::SeqCst);
        self.0.elicitation.close();
        for client in self.authorization_clients() {
            client.cancel();
        }
    }
}
