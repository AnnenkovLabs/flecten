//! The modules of a workspace at work.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use fl_base::{Abort, BoxFuture, Error, Result, utf16};
use fl_events::hooks::HookDefinitions;
use fl_events::module_surface::{ModuleDelivery, ModuleSurfaceInput};
use fl_events::{Message, ToolResult};
use fl_ports::{
    HarnessService, ModuleServersPort, ModuleSessionPort, ServiceLayer, Services, ServicesFactory,
    Tool, ToolContext,
};
use indexmap::IndexMap;

use crate::catalog::ModuleCatalog;
use crate::generation::ModuleGeneration;
use crate::platform::PlatformReport;
use crate::project::ProjectPlatforms;
use crate::scope::ModuleScope;
use crate::{lock, session_state, tool};

/// Whether the user trusts the folder of the workspace.
pub type Trusted = Arc<dyn Fn() -> bool + Send + Sync>;

/// UTF-16 units kept of the error of a service.
const ERROR_LENGTH: usize = 2000;

/// What the modules of a workspace work with.
pub struct ModuleRuntimeOptions {
    pub catalog: ModuleCatalog,
    pub trusted: Trusted,
    pub servers: Arc<dyn ModuleServersPort>,
    pub services: ServicesFactory,
}

/// Loads modules for conversations and the project, and serves them to the model and the window.
#[derive(Clone)]
pub struct ModuleRuntime(pub(crate) Arc<RuntimeInner>);

pub(crate) struct RuntimeInner {
    pub catalog: ModuleCatalog,
    pub trusted: Trusted,
    pub servers: Arc<dyn ModuleServersPort>,
    pub report: PlatformReport,
    pub project: ProjectPlatforms,
    factory: ServicesFactory,
    /// Last error of each module outside of a call.
    pub platform_errors: Arc<Mutex<IndexMap<String, String>>>,
    sessions: Mutex<Sessions>,
    this: Weak<RuntimeInner>,
}

#[derive(Default)]
struct Sessions {
    /// Loaded modules by the session that owns the conversation.
    scopes: IndexMap<String, ModuleScope>,
    /// Owner by participant, and everybody of a shared conversation by owner.
    owners: HashMap<String, String>,
    participants: HashMap<String, HashSet<String>>,
}

impl Sessions {
    fn owner<'a>(&'a self, session_id: &'a str) -> &'a str {
        self.owners
            .get(session_id)
            .map_or(session_id, String::as_str)
    }
}

impl ModuleRuntime {
    pub fn new(options: ModuleRuntimeOptions) -> Self {
        let ModuleRuntimeOptions {
            catalog,
            trusted,
            servers,
            services: factory,
        } = options;
        let platform_errors = Arc::new(Mutex::new(IndexMap::new()));
        let report: PlatformReport = {
            let errors = Arc::clone(&platform_errors);
            Arc::new(move |module, error| {
                let text = utf16::head(&error.message, ERROR_LENGTH).to_owned();
                lock(&errors).insert(module.to_owned(), text);
            })
        };
        Self(Arc::new_cyclic(|this: &Weak<RuntimeInner>| {
            let runtime = this.clone();
            let validate = move |layers| match runtime.upgrade() {
                Some(runtime) => runtime.validate_project(layers),
                None => Ok(()),
            };
            let project = ProjectPlatforms::new(
                catalog.clone(),
                Arc::clone(&trusted),
                Arc::clone(&report),
                Box::new(validate),
            );
            let sessions = Mutex::default();
            RuntimeInner {
                catalog,
                trusted,
                servers,
                report,
                project,
                factory,
                platform_errors,
                sessions,
                this: this.clone(),
            }
        }))
    }

    pub fn catalog(&self) -> &ModuleCatalog {
        &self.0.catalog
    }

    /// The `module` tool of an agent that works.
    pub fn tool(&self) -> Arc<dyn Tool> {
        tool::module_tool(self.clone())
    }

    /// The `module` tool of an agent that only looks: the Talker finds modules, the Worker runs
    /// them.
    pub fn inspection_tool(&self) -> Arc<dyn Tool> {
        tool::inspection_tool(self.clone())
    }

    /// Loads the services of the project, before a chat is opened or its journal read.
    pub fn prepare_project<'a>(&'a self, signal: &'a Abort) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.0.prepare_project(signal))
    }

    /// Unloads everything; nothing can be loaded again.
    pub fn dispose(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.0.catalog.close();
            let sessions = std::mem::take(&mut *self.0.sessions());
            let closed = sessions.scopes.into_values().map(|scope| scope.close());
            futures_util::future::join_all(closed).await;
            self.0.project.close().await;
        })
    }

    pub(crate) fn scope(&self, session_id: &str) -> ModuleScope {
        let mut sessions = self.0.sessions();
        let owner = sessions.owner(session_id).to_owned();
        let create = || ModuleScope::new(owner.clone(), self.0.this.clone());
        sessions
            .scopes
            .entry(owner.clone())
            .or_insert_with(create)
            .clone()
    }

    /// Joins a chat to the conversation of `owner`, before either has loaded modules.
    async fn share(&self, owner: &str, participant: &str) -> Result<()> {
        if owner == participant {
            return Ok(());
        }
        {
            let sessions = self.0.sessions();
            let previous = sessions.owners.get(participant);
            if sessions.owners.contains_key(owner) || previous.is_some_and(|known| known != owner) {
                let text = "A module session already belongs to another conversation";
                return Err(Error::invalid(text));
            }
            if sessions.scopes.contains_key(participant) {
                let text = "Share module sessions before activating their runtimes";
                return Err(Error::invalid(text));
            }
        }
        let cwd = self.0.catalog.cwd().to_owned();
        session_state::inherit(cwd, owner.into(), participant.into()).await?;
        let mut sessions = self.0.sessions();
        sessions.owners.insert(participant.into(), owner.into());
        let members = sessions.participants.entry(owner.into()).or_default();
        members.extend([owner.to_owned(), participant.to_owned()]);
        Ok(())
    }

    /// Unloads the modules of a conversation with its last participant.
    async fn leave(&self, session_id: &str) {
        let scope = {
            let mut sessions = self.0.sessions();
            let owner = sessions.owner(session_id).to_owned();
            if let Some(members) = sessions.participants.get_mut(&owner) {
                if !members.remove(session_id) || !members.is_empty() {
                    return;
                }
                sessions.participants.remove(&owner);
                sessions.owners.retain(|_, known| *known != owner);
            }
            sessions.scopes.shift_remove(&owner)
        };
        if let Some(scope) = scope {
            scope.close().await;
        }
    }
}

impl RuntimeInner {
    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        lock(&self.sessions)
    }

    pub fn open_scope(&self, session_id: &str) -> Option<ModuleScope> {
        let sessions = self.sessions();
        sessions.scopes.get(sessions.owner(session_id)).cloned()
    }

    /// A module as the conversation has it loaded.
    pub fn loaded(&self, session_id: &str, name: &str) -> Option<Arc<ModuleGeneration>> {
        self.open_scope(session_id)?.require(name).ok()
    }

    pub async fn prepare_project(&self, signal: &Abort) -> Result<()> {
        self.project.prepare(self.services(None), signal).await
    }

    pub fn services(&self, session_id: Option<&str>) -> Arc<dyn Services> {
        let (runtime, session_id) = (self.this.clone(), session_id.map(str::to_owned));
        (self.factory)(Arc::new(move || {
            let runtime = runtime.upgrade();
            runtime
                .map(|runtime| runtime.layers(session_id.as_deref()))
                .unwrap_or_default()
        }))
    }

    /// Services of the project first, then those of the conversation.
    fn layers(&self, session_id: Option<&str>) -> Vec<Arc<dyn ServiceLayer>> {
        let mut layers = self.project.layers();
        if (self.trusted)()
            && let Some(scope) = session_id.and_then(|id| self.open_scope(id))
        {
            layers.extend(self.enabled_layers(&scope));
        }
        layers
    }

    fn enabled_layers(&self, scope: &ModuleScope) -> Vec<Arc<dyn ServiceLayer>> {
        let catalog = self.catalog.current();
        let active = scope.generations().into_iter().filter(|generation| {
            let current = catalog.modules.get(generation.name());
            current.is_some_and(|module| module.view.enabled)
        });
        active.filter_map(|generation| generation.layer()).collect()
    }

    /// Checks that the services of `layers` fit together and with the harness.
    pub fn validate(&self, layers: Vec<Arc<dyn ServiceLayer>>) -> Result<()> {
        (self.factory)(Arc::new(move || layers.clone())).validate(HarnessService::ALL)
    }

    /// Checks new services of the project against each other and every open conversation.
    fn validate_project(&self, layers: Vec<Arc<dyn ServiceLayer>>) -> Result<()> {
        self.validate(layers.clone())?;
        let scopes: Vec<ModuleScope> = self.sessions().scopes.values().cloned().collect();
        scopes.iter().try_for_each(|scope| {
            self.validate(
                layers
                    .iter()
                    .cloned()
                    .chain(self.enabled_layers(scope))
                    .collect(),
            )
        })
    }
}

impl ModuleSessionPort for ModuleRuntime {
    fn has_modules(&self) -> bool {
        !self.0.catalog.current().modules.is_empty()
    }

    fn share_session<'a>(
        &'a self,
        owner: &'a str,
        participant: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.share(owner, participant))
    }

    fn services(&self, session_id: Option<&str>) -> Arc<dyn Services> {
        self.0.services(session_id)
    }

    fn prepare<'a>(
        &'a self,
        session_id: &'a str,
        history: &'a [Message],
        signal: Abort,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if !(self.0.trusted)() {
                return Ok(());
            }
            self.0.prepare_project(&signal).await?;
            self.scope(session_id).prepare(history, &signal).await
        })
    }

    fn before_turn<'a>(
        &'a self,
        session_id: &'a str,
        history: &'a [Message],
        signal: Abort,
    ) -> BoxFuture<'a, Result<Option<ModuleDelivery>>> {
        Box::pin(async move {
            if !(self.0.trusted)() {
                return Ok(None);
            }
            self.0.prepare_project(&signal).await?;
            self.scope(session_id).before_turn(history, &signal).await
        })
    }

    fn hooks(&self, session_id: &str) -> HookDefinitions {
        let scope = self.0.open_scope(session_id).filter(|_| (self.0.trusted)());
        scope
            .map(|scope| scope.hooks(&self.0.catalog.current()))
            .unwrap_or_default()
    }

    fn invoke_surface(
        &self,
        input: ModuleSurfaceInput,
        context: ToolContext,
    ) -> BoxFuture<'static, Result<ToolResult>> {
        let runtime = self.clone();
        Box::pin(async move { runtime.run_surface(input, context).await })
    }

    fn close<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.leave(session_id).await;
            Ok(())
        })
    }
}
