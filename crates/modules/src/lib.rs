//! Modules: packages of guides, tools, hooks, pages and services that the user installs into a
//! project and trusts by revision.

mod catalog;
mod commands;
mod download;
mod generation;
mod install;
mod interface;
mod lease;
mod lines;
mod manifest;
mod marketplace;
mod package;
mod platform;
mod project;
mod resolve;
mod runtime;
mod scope;
mod servers;
mod service;
mod session_state;
mod state;
mod tool;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use catalog::{CatalogModule, CatalogSnapshot, ModuleCatalog, ModulesConfigSource};
pub use commands::{MODULE_COMMANDS, module_commands};
pub use install::{install_module, publish_module};
pub use interface::SurfaceTarget;
pub use lines::ModuleFolderReader;
pub use manifest::{
    ManifestDaemon, ManifestEndpoint, ManifestMcp, ManifestPlatform, ManifestResource,
    ManifestRuntime, ManifestServer, ManifestSurface, ModuleManifest, RUNTIME_SERVER,
};
pub use package::{MANIFEST, ModuleFiles, ModulePackage, read_module};
pub use platform::MODULE_FAILED;
pub use resolve::{ModuleMap, resolve_modules};
pub use runtime::{ModuleRuntime, ModuleRuntimeOptions, Trusted};
pub use service::{ModuleService, ModuleServiceOptions};

/// State stays usable after a panic of its holder.
pub(crate) fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
