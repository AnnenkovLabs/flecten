//! What the window shows about modules.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_proto::module_interface::ModuleInterface;
use fl_proto::modules::{ModuleError, ModuleState, ModuleSurface};
use indexmap::IndexMap;

use crate::catalog::CatalogModule;
use crate::generation::ModuleGeneration;
use crate::lock;
use crate::runtime::ModuleRuntime;
use crate::scope::ModuleScope;

impl ModuleRuntime {
    /// Everything the window shows about modules, for one chat or the workspace.
    pub fn state<'a>(&'a self, session_id: Option<&'a str>) -> BoxFuture<'a, Result<ModuleState>> {
        Box::pin(async move {
            let runtime = &self.0;
            runtime.catalog.refresh(false).await?;
            runtime.prepare_project(&Abort::new()).await?;
            let catalog = runtime.catalog.current();
            let scope = session_id.and_then(|id| runtime.open_scope(id));
            let active = scope
                .as_ref()
                .map(ModuleScope::generations)
                .unwrap_or_default();
            let selected = match (runtime.trusted)() {
                true => self.selected_interfaces(),
                false => Vec::new(),
            };
            let errors = lock(&runtime.platform_errors).clone().into_iter();
            let services = runtime
                .project
                .error()
                .map(|error| ("project services".to_owned(), error));
            let more = errors
                .chain(services)
                .map(|(path, message)| ModuleError { path, message });
            Ok(ModuleState {
                revision: catalog.revision,
                modules: catalog
                    .modules
                    .values()
                    .map(|module| module.view.clone())
                    .collect(),
                active: scope.map(|scope| scope.references()).unwrap_or_default(),
                surfaces: surfaces(&active, &selected),
                interfaces: selected.iter().map(interface).collect(),
                services: Some(runtime.services(session_id).inspect()),
                errors: catalog.errors.iter().cloned().chain(more).collect(),
            })
        })
    }
}

/// Pages of active modules and of those whose interface the user chose. A page with a place in the
/// window appears only for a chosen one.
fn surfaces(active: &[Arc<ModuleGeneration>], selected: &[CatalogModule]) -> Vec<ModuleSurface> {
    let mut surfaces = IndexMap::new();
    for module in active
        .iter()
        .map(|generation| &generation.module)
        .chain(selected)
    {
        let name = &module.package.manifest.name;
        let chosen = selected
            .iter()
            .any(|module| module.package.manifest.name == *name);
        for surface in &module.package.manifest.surfaces {
            if surface.placement.is_some() && !chosen {
                continue;
            }
            let view = ModuleSurface {
                module: name.clone(),
                id: surface.id.clone(),
                title: surface.title.clone(),
                revision: module.package.revision.clone(),
                placement: surface.placement.clone(),
                harness: surface.harness.clone(),
            };
            surfaces.insert((name.clone(), surface.id.clone()), view);
        }
    }
    surfaces.into_values().collect()
}

fn interface(module: &CatalogModule) -> ModuleInterface {
    let manifest = &module.package.manifest;
    let placed = manifest
        .surfaces
        .iter()
        .filter(|surface| surface.placement.is_some());
    ModuleInterface {
        module: manifest.name.clone(),
        revision: module.package.revision.clone(),
        styles: manifest.styles.len() as u64,
        surfaces: placed.map(|surface| surface.id.clone()).collect(),
    }
}
