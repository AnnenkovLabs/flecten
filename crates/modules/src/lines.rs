//! Modules for the parts of the app that only look at their folders.

use std::path::{Path, PathBuf};

use fl_base::{BoxFuture, Error, Result, task};
use fl_ports::{LinesModule, LinesModules, ModuleCopy, ModuleDaemon, ModuleFolders};

use crate::catalog::{CatalogModule, ModuleCatalog};
use crate::generation::copy;
use crate::package::read_module;

fn seen(module: &CatalogModule) -> LinesModule {
    let daemon = module.package.manifest.daemon.as_ref();
    LinesModule {
        name: module.view.name.clone(),
        revision: module.view.revision.clone(),
        enabled: module.view.enabled,
        trusted: module.view.trusted,
        daemon: daemon.map(|daemon| ModuleDaemon {
            entry: daemon.entry.clone(),
            channels: daemon.channels.iter().map(Into::into).collect(),
            events: daemon.events.iter().map(Into::into).collect(),
        }),
    }
}

impl LinesModules for ModuleCatalog {
    fn refresh(&self) -> BoxFuture<'static, Result<Vec<LinesModule>>> {
        let refreshed = ModuleCatalog::refresh(self, false);
        Box::pin(async move { Ok(refreshed.await?.modules.values().map(seen).collect()) })
    }

    fn copy(
        &self,
        name: &str,
        revision: &str,
        cwd: PathBuf,
    ) -> BoxFuture<'static, Result<Box<dyn ModuleCopy>>> {
        let catalog = self.current();
        let module = catalog
            .modules
            .get(name)
            .filter(|it| it.package.revision == revision);
        let Some(module) = module else {
            let error = Error::invalid(format!("Module {name} changed. Read the modules again."));
            return Box::pin(std::future::ready(Err(error)));
        };
        let copied = copy(&cwd, module);
        Box::pin(async move { Ok(Box::new(copied.await?) as Box<dyn ModuleCopy>) })
    }
}

/// Reads the folders that the agent wants to install as modules.
pub struct ModuleFolderReader;

impl ModuleFolders for ModuleFolderReader {
    fn module_name(&self, folder: &Path) -> BoxFuture<'static, Result<String>> {
        let folder = folder.to_owned();
        let read = move || Ok(read_module(&folder)?.manifest.name);
        task::blocking("read module", Box::new(read))
    }
}
