//! Pages and styles of modules in the window. They are there before a chat exists and start nothing.

use fl_base::{BoxFuture, Error, Result};
use fl_events::ToolResult;
use fl_events::module_surface::ModuleSurfaceInput;
use fl_ports::ToolContext;
use fl_proto::Validate;
use fl_proto::module_interface::{MODULE_SURFACE_BYTES, ModuleHostCommand};
use fl_proto::modules::{ModuleFrameMethod, ModuleFrameRequest};

use crate::catalog::CatalogModule;
use crate::manifest::ManifestSurface;
use crate::runtime::ModuleRuntime;
use crate::tool::{listed, read_page, tool_view};

/// Bytes of one style sheet.
const STYLE_BYTES: usize = 256_000;

/// Command with which a page changes the styles of the window.
const STYLES_COMMAND: &str = "interface.styles";

/// A page of a module as the window has it open.
#[derive(Debug, Clone, Copy)]
pub struct SurfaceTarget<'a> {
    /// The chat it is open in; none before a chat exists.
    pub session_id: Option<&'a str>,
    pub module: &'a str,
    pub surface: &'a str,
    /// Revision of the module that the window loaded.
    pub revision: &'a str,
}

impl ModuleRuntime {
    /// Modules whose interface the user chose, enabled ones only.
    pub(crate) fn selected_interfaces(&self) -> Vec<CatalogModule> {
        let catalog = self.0.catalog.current();
        let modules = catalog.modules.values();
        let selected =
            modules.filter(|module| module.view.enabled && module.view.interface_enabled);
        selected.cloned().collect()
    }

    /// The document of a page.
    pub fn surface_html<'a>(&'a self, target: SurfaceTarget<'a>) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let (source, surface) = self.surface(target).await?;
            source
                .package
                .text(&surface.entry, MODULE_SURFACE_BYTES)
                .map(str::to_owned)
        })
    }

    /// The style sheets of a module whose interface is chosen.
    pub fn styles<'a>(
        &'a self,
        module: &'a str,
        revision: &'a str,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        Box::pin(async move {
            let source = self.source(None, module, revision).await?;
            let sheets = source.package.manifest.styles.iter();
            sheets
                .map(|path| source.package.text(path, STYLE_BYTES).map(str::to_owned))
                .collect()
        })
    }

    /// Whether the manifest grants the page what it asks of the harness; fails when it does not.
    pub fn authorize<'a>(
        &'a self,
        target: SurfaceTarget<'a>,
        request: &'a ModuleFrameRequest,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (_, surface) = self.surface(target).await?;
            let command = request.command.as_ref().map(ModuleHostCommand::kind);
            if command == Some(STYLES_COMMAND) && !self.is_selected(target.module) {
                let text = "Select this module interface before changing the application styles";
                return Err(Error::invalid(text));
            }
            let harness = &surface.harness;
            let allowed = match request.method {
                ModuleFrameMethod::Snapshot => harness.state,
                ModuleFrameMethod::Subscribe => harness.events,
                ModuleFrameMethod::Request => command.is_some_and(|command| {
                    harness.commands.iter().any(|granted| granted == command)
                }),
                ModuleFrameMethod::Tools | ModuleFrameMethod::Call | ModuleFrameMethod::Read => {
                    false
                }
            };
            if !allowed {
                return Err(Error::invalid(
                    "Harness access is not granted to this surface",
                ));
            }
            Ok(())
        })
    }

    /// Answers a page with the tools and guides that its manifest grants it.
    pub(crate) async fn run_surface(
        &self,
        input: ModuleSurfaceInput,
        context: ToolContext,
    ) -> Result<ToolResult> {
        if !(self.0.trusted)() {
            return Err(Error::invalid("Project trust required"));
        }
        let ModuleSurfaceInput {
            name,
            surface,
            revision,
            mut request,
        } = input;
        request.validate("")?;
        let catalog = self.0.catalog.refresh(false).await?;
        if !catalog
            .modules
            .get(&name)
            .is_some_and(|module| module.view.enabled)
        {
            return Err(Error::invalid("Module is no longer enabled"));
        }
        let target = SurfaceTarget {
            session_id: Some(&context.session_id),
            module: &name,
            surface: &surface,
            revision: &revision,
        };
        self.surface(target).await?;
        let scope = self.scope(&context.session_id);
        scope.prepare(&[], &context.signal).await?;
        if scope.require(&name).is_err() {
            if !self.is_selected(&name) {
                return Err(Error::invalid("Module is not active"));
            }
            scope.change(&name, true, &context.signal).await?;
        }
        let generation = scope.require(&name)?;
        if generation.module.package.revision != revision {
            return Err(reopen());
        }
        let surface = generation.surface(&surface)?;
        match request.method {
            ModuleFrameMethod::Tools => {
                let tools = generation.tools().into_iter();
                let granted = tools.filter(|tool| surface.tools.contains(&tool.spec().name));
                listed(&granted.map(|tool| tool_view(&*tool)).collect::<Vec<_>>())
            }
            ModuleFrameMethod::Call => {
                let tool = request.tool.filter(|tool| surface.tools.contains(tool));
                let denied = || Error::invalid("Tool is not granted to this surface");
                let tool = tool.ok_or_else(denied)?;
                generation
                    .call(&tool, request.arguments.unwrap_or_default(), context)
                    .await
            }
            method => {
                let granted = |id: &String| {
                    method == ModuleFrameMethod::Read && surface.resources.contains(id)
                };
                let denied = || Error::invalid("Resource is not granted to this surface");
                let id = request.resource.filter(granted).ok_or_else(denied)?;
                Ok(read_page(
                    generation.resource(&id)?,
                    &name,
                    &id,
                    request.offset,
                ))
            }
        }
    }

    fn is_selected(&self, name: &str) -> bool {
        let catalog = self.0.catalog.current();
        catalog
            .modules
            .get(name)
            .is_some_and(|module| module.view.interface_enabled)
    }

    async fn surface(&self, target: SurfaceTarget<'_>) -> Result<(CatalogModule, ManifestSurface)> {
        let source = self
            .source(target.session_id, target.module, target.revision)
            .await?;
        let surfaces = source.package.manifest.surfaces.iter();
        let surface = surfaces
            .into_iter()
            .find(|surface| surface.id == target.surface)
            .cloned();
        let surface = surface.ok_or_else(|| Error::invalid("Unknown module surface"))?;
        Ok((source, surface))
    }

    /// The module in the revision that the window has: the loaded one, or the one of now when its
    /// interface is chosen.
    async fn source(
        &self,
        session_id: Option<&str>,
        name: &str,
        revision: &str,
    ) -> Result<CatalogModule> {
        let catalog = self.0.catalog.refresh(false).await?;
        let current = catalog
            .modules
            .get(name)
            .filter(|module| module.view.enabled);
        let current = current
            .filter(|_| (self.0.trusted)())
            .ok_or_else(|| Error::invalid("Module is not trusted or enabled"))?;
        let loaded = session_id.and_then(|id| self.0.loaded(id, name));
        if let Some(loaded) = loaded.filter(|it| it.module.package.revision == revision) {
            return Ok(loaded.module.clone());
        }
        let chosen = current.view.interface_enabled && current.package.revision == revision;
        chosen.then(|| current.clone()).ok_or_else(reopen)
    }
}

fn reopen() -> Error {
    Error::invalid("Module surface changed. Reopen it.")
}
