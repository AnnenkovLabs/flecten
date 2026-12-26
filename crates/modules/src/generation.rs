//! One revision of a module at work: its files, servers, hooks and services.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Error, Result, task};
use fl_events::ToolResult;
use fl_events::hooks::{HookDefinition, HookDefinitions, HookSource};
use fl_ports::{
    ModuleServers, ModuleServersPort, ServiceLayer, Services, Tool, ToolContext, with_spec,
};
use fl_proto::hooks::HookName;
use fl_proto::module_marketplace::PlatformScope;

use crate::catalog::CatalogModule;
use crate::lease::Leases;
use crate::manifest::ManifestSurface;
use crate::package::ModuleFiles;
use crate::platform::{PlatformInput, PlatformLayer, PlatformReport, open_platform};
use crate::servers::start_servers;

/// Bytes of a guide that the model or a page reads.
const RESOURCE_BYTES: usize = 512_000;

/// What a session gives to the modules it loads.
pub(crate) struct GenerationHost<'a> {
    pub cwd: &'a Path,
    pub session_id: &'a str,
    pub servers: &'a dyn ModuleServersPort,
    /// The services as the session sees them.
    pub services: Arc<dyn Services>,
    pub report: PlatformReport,
}

/// A module loaded for a conversation. It stays as it is until the conversation takes another
/// revision at a turn.
pub(crate) struct ModuleGeneration {
    pub module: CatalogModule,
    pub hooks: HookDefinitions,
    pub platform: Option<PlatformLayer>,
    servers: Arc<dyn ModuleServers>,
    /// Heading and instructions.
    intro: String,
    leases: Leases,
}

impl ModuleGeneration {
    /// Copies the module, starts its services and servers and waits until all of them work.
    pub async fn open(
        host: &GenerationHost<'_>,
        module: CatalogModule,
        signal: &Abort,
    ) -> Result<Self> {
        let intro = intro(&module)?;
        let files = copy(host.cwd, &module).await?;
        let scope = module
            .package
            .manifest
            .platform
            .as_ref()
            .map(|platform| platform.scope);
        let platform = if scope == Some(PlatformScope::Session) {
            let input = PlatformInput {
                module: &module.package,
                files: files.clone(),
                workspace: host.cwd,
                session_id: Some(host.session_id),
                services: Arc::clone(&host.services),
                report: Arc::clone(&host.report),
            };
            Some(open_platform(input, signal).await?)
        } else {
            None
        };
        let servers = match start_servers(host, &module, files.root(), signal).await {
            Ok(servers) => servers,
            Err(error) => {
                if let Some(platform) = &platform {
                    platform.retire().await;
                }
                return Err(error);
            }
        };
        let hooks = hooks(&module, files.root());
        let leases = {
            let (servers, platform) = (Arc::clone(&servers), platform.clone());
            Leases::new(Box::new(move || {
                Box::pin(async move {
                    servers.close().await;
                    if let Some(platform) = platform {
                        platform.retire().await;
                    }
                    drop(files);
                })
            }))
        };
        Ok(Self {
            module,
            hooks,
            platform,
            servers,
            intro,
            leases,
        })
    }

    pub fn name(&self) -> &str {
        &self.module.package.manifest.name
    }

    /// Whether this is `module`, still at work.
    pub fn serves(&self, module: &CatalogModule) -> bool {
        self.module.package.revision == module.package.revision
            && self.platform.as_ref().is_none_or(PlatformLayer::is_alive)
    }

    /// The services as a layer.
    pub fn layer(&self) -> Option<Arc<dyn ServiceLayer>> {
        let platform = self.platform.clone()?;
        Some(Arc::new(platform))
    }

    /// What the model reads about the module.
    pub fn text(&self) -> String {
        let mut parts = vec![self.intro.clone()];
        parts.extend(self.servers.instructions().into_iter().map(|instructions| {
            format!(
                "### Server instructions: {}\n\n{}",
                instructions.server, instructions.text
            )
        }));
        parts.push("### Connections".into());
        parts.extend(self.servers.statuses().into_iter().map(|status| {
            let error = status.error.filter(|error| !error.is_empty());
            let error = error.map(|error| format!(" ({error})")).unwrap_or_default();
            format!("- {}: {}{error}", status.id, status.state.as_str())
        }));
        parts.push("### Resources".into());
        let resources = self.module.package.manifest.resources.iter();
        parts.extend(resources.map(|item| format!("- {}: {}", item.id, item.description)));
        parts.push("### Tools".into());
        parts.extend(self.tools().iter().map(|tool| {
            let spec = tool.spec();
            format!("- {}: {}", spec.name, spec.description)
        }));
        parts.join("\n\n")
    }

    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.servers.tools()
    }

    /// Runs a tool of the module with the rights and logs of the session.
    pub async fn call(
        &self,
        name: &str,
        args: JsonObject,
        context: ToolContext,
    ) -> Result<ToolResult> {
        let tool = self
            .tools()
            .into_iter()
            .find(|tool| tool.spec().name == name);
        let mut tool = tool.ok_or_else(|| {
            Error::invalid(format!("Unknown module tool: {name}. List tools again."))
        })?;
        let runtime = self.module.package.manifest.runtime.as_ref();
        let read_only = runtime.and_then(|runtime| runtime.read_only_tools.as_ref());
        if read_only.is_some_and(|names| names.iter().any(|known| known == name)) {
            let mut spec = tool.spec().clone();
            spec.mutating = false;
            spec.trusted_read_only = true;
            tool = with_spec(tool, spec);
        }
        let nested = context.tools.clone().ok_or_else(|| {
            Error::invalid("Module tools require the guarded agent execution path")
        })?;
        let lease = self.leases.acquire(false);
        let _lease = lease.ok_or_else(|| Error::invalid("Module generation was retired"))?;
        Ok(nested.invoke(tool, args.into(), context).await)
    }

    /// A guide of the module.
    pub fn resource(&self, id: &str) -> Result<&str> {
        let package = &self.module.package;
        let resource = package
            .manifest
            .resources
            .iter()
            .find(|resource| resource.id == id);
        let unknown = || Error::invalid(format!("Unknown module resource: {id}"));
        package.text(&resource.ok_or_else(unknown)?.path, RESOURCE_BYTES)
    }

    pub fn surface(&self, id: &str) -> Result<&ManifestSurface> {
        let surfaces = &self.module.package.manifest.surfaces;
        surfaces
            .iter()
            .find(|surface| surface.id == id)
            .ok_or_else(|| Error::invalid(format!("Unknown module surface: {id}")))
    }

    /// Ends the module once its running calls have ended. Resolves at once while there are some.
    pub fn retire(&self) -> BoxFuture<'static, ()> {
        self.leases.retire()
    }
}

/// The private copy of a module, written off the async threads.
pub(crate) fn copy(cwd: &Path, module: &CatalogModule) -> BoxFuture<'static, Result<ModuleFiles>> {
    let (cwd, package) = (cwd.to_owned(), module.package.clone());
    task::blocking(
        "copy module",
        Box::new(move || ModuleFiles::copy(&cwd, &package)),
    )
}

fn intro(module: &CatalogModule) -> Result<String> {
    let package = &module.package;
    let manifest = &package.manifest;
    let mut parts = vec![
        format!("## Module: {}", manifest.name),
        format!(
            "Version: {}\nRevision: {}",
            manifest.version, package.revision
        ),
    ];
    for path in &manifest.instructions {
        parts.push(package.instruction(path)?.to_owned());
    }
    Ok(parts.join("\n\n"))
}

fn hooks(module: &CatalogModule, root: &Path) -> HookDefinitions {
    let manifest = &module.package.manifest;
    let source = HookSource::Module {
        name: manifest.name.clone(),
        revision: module.package.revision.clone(),
    };
    let mut definitions = BTreeMap::new();
    for &event in HookName::ALL {
        let hooks = manifest.hooks.get(event).iter().map(|hook| {
            let mut configuration = hook.clone();
            if cfg!(windows) {
                // cmd.exe leaves `$NAME` as it is, so the documented variable gets its own
                // spelling there.
                configuration.command = configuration
                    .command
                    .replace("$FLECTEN_MODULE_ROOT", "%FLECTEN_MODULE_ROOT%");
            }
            let env = configuration.env.get_or_insert_default();
            env.insert(
                "FLECTEN_MODULE_ROOT".into(),
                root.to_string_lossy().into_owned(),
            );
            HookDefinition {
                configuration,
                source: Some(source.clone()),
            }
        });
        let hooks: Vec<HookDefinition> = hooks.collect();
        if !hooks.is_empty() {
            definitions.insert(event, hooks);
        }
    }
    definitions
}
