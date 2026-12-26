//! A workspace with modules, and the parts of the app around it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::{HarnessConfig, McpServerConfig};
use fl_events::ToolResult;
use fl_events::mcp_status::{McpServerState, McpServerStatus};
use fl_modules::{ModuleRuntime, ModuleService, ModuleServiceOptions, read_module};
use fl_ports::testing::{FakeTool, tool_context};
use fl_ports::{
    ConfigChange, ConfigHost, HarnessService, ModuleServers, ModuleServersPort, NestedTools,
    ServerInstructions, ServiceCall, ServiceLayers, ServiceLive, ServiceNext, ServiceReply,
    Services, Tool, ToolContext,
};
use fl_proto::modules::{ModuleChange, ModuleServiceMode, ModuleServiceView};
use serde_json::{Value, json};

/// Writes a module with a manifest of its name and `extras`.
pub fn pack(root: &Path, name: &str, extras: Value, files: &[(&str, &str)]) {
    let mut manifest = json!({
        "schemaVersion": 1, "name": name, "version": "1.0.0", "description": name,
    });
    for (key, value) in extras.as_object().unwrap() {
        manifest[key] = value.clone();
    }
    for (path, content) in files {
        write(&root.join(path), content);
    }
    write(
        &root.join(".flecten-module/module.json"),
        &manifest.to_string(),
    );
}

pub fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

pub async fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not happen");
}

/// Settings in memory.
pub struct Settings {
    cwd: PathBuf,
    config: Mutex<Arc<HarnessConfig>>,
    pub fails: AtomicBool,
}

impl ConfigHost for Settings {
    fn cwd(&self) -> PathBuf {
        self.cwd.clone()
    }

    fn config(&self) -> Arc<HarnessConfig> {
        Arc::clone(&self.config.lock().unwrap())
    }

    fn commit(&self, change: ConfigChange, _: Vec<String>) -> BoxFuture<'static, Result<()>> {
        let mut config = self.config.lock().unwrap();
        let saved = match self.fails.load(Ordering::Relaxed) {
            true => Err(Error::internal("The settings file is read-only")),
            false => change(&config).map(|next| *config = Arc::new(next)),
        };
        Box::pin(std::future::ready(saved))
    }
}

/// Servers that answer with their module and folder. One in `broken` never gets ready.
#[derive(Default)]
pub struct Servers {
    pub broken: Mutex<HashSet<String>>,
    pub started: Mutex<Vec<(String, McpServerConfig)>>,
    pub closed: Arc<Mutex<Vec<String>>>,
}

struct Running {
    ids: Vec<String>,
    tools: Vec<Arc<dyn Tool>>,
    statuses: Vec<McpServerStatus>,
    closed: Arc<Mutex<Vec<String>>>,
}

impl ModuleServersPort for Servers {
    fn connect(
        &self,
        servers: Vec<(String, McpServerConfig)>,
        _: &Path,
        module: &str,
    ) -> BoxFuture<'static, Result<Arc<dyn ModuleServers>>> {
        let broken = self.broken.lock().unwrap().contains(module);
        let ids: Vec<String> = servers.iter().map(|(id, _)| id.clone()).collect();
        let status = |id: &String| McpServerStatus {
            error: broken.then(|| "BAD_GENERATION".to_owned()),
            ..McpServerStatus::new(
                id,
                if broken {
                    McpServerState::Failed
                } else {
                    McpServerState::Ready
                },
            )
        };
        let running = Running {
            tools: ids
                .iter()
                .map(|id| {
                    let mut tool = FakeTool::new(&format!("mcp_{id}_measure"), "48 frames");
                    tool.spec.mutating = true;
                    Arc::new(tool) as Arc<dyn Tool>
                })
                .collect(),
            statuses: ids.iter().map(status).collect(),
            ids,
            closed: Arc::clone(&self.closed),
        };
        self.started.lock().unwrap().extend(servers);
        Box::pin(async move { Ok(Arc::new(running) as Arc<dyn ModuleServers>) })
    }
}

impl ModuleServers for Running {
    fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.tools.clone()
    }

    fn statuses(&self) -> Vec<McpServerStatus> {
        self.statuses.clone()
    }

    fn instructions(&self) -> Vec<ServerInstructions> {
        let text = |server: &String| ServerInstructions {
            server: server.clone(),
            text: "Measure first.".into(),
        };
        self.ids.iter().map(text).collect()
    }

    fn close(&self) -> BoxFuture<'static, ()> {
        self.closed.lock().unwrap().extend(self.ids.clone());
        Box::pin(std::future::ready(()))
    }
}

/// The layers in order, as the app applies them.
struct Layers(ServiceLayers);

pub fn services(layers: ServiceLayers) -> Arc<dyn Services> {
    Arc::new(Layers(layers))
}

impl Services for Layers {
    fn has(&self, id: &str) -> bool {
        self.inspect().iter().any(|view| view.service == id)
    }

    fn signature(&self, id: &str) -> Option<String> {
        let layers = (self.0)();
        let mut all = layers.iter().flat_map(|layer| layer.registrations());
        all.find(|registration| registration.id == id)
            .map(|registration| registration.signature)
    }

    fn inspect(&self) -> Vec<ModuleServiceView> {
        let layers = (self.0)();
        let views = layers.iter().flat_map(|layer| {
            let owner = layer.owner().to_owned();
            layer
                .registrations()
                .into_iter()
                .map(move |it| ModuleServiceView {
                    owner: owner.clone(),
                    service: it.id,
                    mode: it.mode,
                })
        });
        views.collect()
    }

    fn validate(&self, defaults: &[HarnessService]) -> Result<()> {
        let known = defaults
            .iter()
            .map(|it| (it.as_str().to_owned(), it.as_str().to_owned()));
        let mut known: HashMap<String, String> = known.collect();
        let layers = (self.0)();
        let offered = layers.iter().flat_map(|layer| layer.registrations());
        known.extend(offered.map(|it| (it.id, it.signature)));
        for layer in &layers {
            for (id, signature) in layer.requirements() {
                if known.get(&id) != Some(&signature) {
                    let text = format!("Missing or incompatible service {id}");
                    return Err(Error::invalid(text));
                }
            }
        }
        Ok(())
    }

    fn invoke(
        &self,
        mut call: ServiceCall,
        fallback: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        let layers = (self.0)();
        call.live.services = Some(services(Arc::clone(&self.0)));
        Box::pin(async move {
            let mut step = fallback;
            let mut held = Vec::new();
            for layer in layers {
                held.push(layer.acquire(false)?);
                for it in layer
                    .registrations()
                    .into_iter()
                    .filter(|it| it.id == call.service)
                {
                    let below = step.take().filter(|_| it.mode == ModuleServiceMode::Wrap);
                    step = Some(Arc::new(move |call| it.handler.call(call, below.clone())));
                }
            }
            let step = step.ok_or_else(|| Error::invalid(format!("Missing {}", call.service)))?;
            step(call).await
        })
    }
}

/// Runs a nested call at once.
struct Nested;

impl NestedTools for Nested {
    fn resolve(&self, name: &str) -> Option<Arc<dyn Tool>> {
        (name == "read").then(|| Arc::new(FakeTool::new("read", "file")) as Arc<dyn Tool>)
    }

    fn names(&self) -> Vec<String> {
        vec!["read".into()]
    }

    fn invoke(
        &self,
        tool: Arc<dyn Tool>,
        args: Value,
        context: ToolContext,
    ) -> BoxFuture<'static, ToolResult> {
        Box::pin(async move {
            let read_only = tool.spec().trusted_read_only;
            let mut result = tool.execute(args, context).await.unwrap();
            result.data = Some(json!({ "readOnly": read_only }));
            result
        })
    }
}

/// A workspace whose settings already know the module folder `.agents/modules`.
pub struct Workspace {
    pub cwd: TempDir,
    pub settings: Arc<Settings>,
    pub servers: Arc<Servers>,
    pub trusted: Arc<AtomicBool>,
    pub modules: ModuleService,
}

impl Workspace {
    pub fn new() -> Self {
        let cwd = temp_dir();
        let settings = Arc::new(Settings {
            cwd: cwd.to_path_buf(),
            config: Mutex::default(),
            fails: AtomicBool::new(false),
        });
        let servers = Arc::new(Servers::default());
        let trusted = Arc::new(AtomicBool::new(true));
        let modules = {
            let trusted = Arc::clone(&trusted);
            ModuleService::new(ModuleServiceOptions {
                host: settings.clone(),
                trusted: Arc::new(move || trusted.load(Ordering::Relaxed)),
                servers: servers.clone(),
                services: Arc::new(services),
            })
        };
        Self {
            cwd,
            settings,
            servers,
            trusted,
            modules,
        }
    }

    pub fn runtime(&self) -> &ModuleRuntime {
        self.modules.runtime()
    }

    /// Folder of a module that the workspace finds.
    pub fn folder(&self, name: &str) -> PathBuf {
        self.cwd.join(".agents/modules").join(name)
    }

    /// Writes a module and trusts it as it is.
    pub async fn add(&self, name: &str, extras: Value, files: &[(&str, &str)]) -> String {
        let root = self.folder(name);
        pack(&root, name, extras, files);
        self.trust(&root).await
    }

    /// Trusts what the folder holds now and gives the revision.
    pub async fn trust(&self, root: &Path) -> String {
        let revision = read_module(root).unwrap().revision;
        let path = root.to_string_lossy().into_owned();
        let trust = ModuleChange::Trust {
            path,
            revision: revision.clone(),
        };
        self.modules.change(trust).await.unwrap();
        revision
    }

    /// Reads the module folders again, as after a report of the watcher.
    pub async fn reread(&self) {
        self.runtime().catalog().refresh(true).await.unwrap();
    }

    pub fn context(&self, session: &str) -> ToolContext {
        let mut context = tool_context(&self.cwd);
        context.session_id = session.into();
        context.tools = Some(Arc::new(Nested));
        context
    }

    /// Runs the `module` tool as the model of a chat.
    pub async fn tool(&self, session: &str, args: Value) -> Result<ToolResult> {
        let tool = self.runtime().tool();
        let args = tool.refine(args).unwrap();
        tool.execute(args, self.context(session)).await
    }

    pub async fn activate(&self, session: &str, name: &str) -> Result<ToolResult> {
        self.tool(session, json!({ "operation": "activate", "name": name }))
            .await
    }

    /// Names of the modules that a chat has loaded.
    pub async fn active(&self, session: &str) -> Vec<String> {
        let state = self.runtime().state(Some(session)).await.unwrap();
        state
            .active
            .into_iter()
            .map(|reference| reference.name)
            .collect()
    }
}

/// A call without anything live.
pub fn call(service: &str, input: Value) -> ServiceCall {
    let (signal, live) = (Abort::new(), ServiceLive::default());
    ServiceCall {
        service: service.into(),
        input,
        signal,
        live,
    }
}
