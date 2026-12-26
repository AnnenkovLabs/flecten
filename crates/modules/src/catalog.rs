//! The modules that a project can use.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fl_base::watch::{Watcher, watch_path};
use fl_base::{Abort, BoxFuture, Error, Result, Serializer, paths, task};
use fl_config::ModulesConfig;
use fl_proto::hooks::HookName;
use fl_proto::modules::{ModuleContributions, ModuleError, ModuleView};

use crate::package::{ModulePackage, read_module};
use crate::resolve::ModuleMap;

/// How long a catalog counts as current without a change of its folders. It finds what a watcher
/// missed.
const RESCAN: Duration = Duration::from_secs(10);

/// Reads the `modules` section of the settings in force.
pub type ModulesConfigSource = Arc<dyn Fn() -> ModulesConfig + Send + Sync>;

/// A module with what the settings say about it.
#[derive(Debug, Clone)]
pub struct CatalogModule {
    pub package: ModulePackage,
    pub view: ModuleView,
}

/// One reading of the module folders.
#[derive(Debug, Clone, Default)]
pub struct CatalogSnapshot {
    /// Grows with every difference to the reading before.
    pub revision: u64,
    pub modules: ModuleMap,
    pub errors: Vec<ModuleError>,
    pub config: ModulesConfig,
}

/// Follows the module folders. Only the catalog changes with them: a running session takes a new
/// revision at its next turn.
#[derive(Clone)]
pub struct ModuleCatalog(Arc<Shared>);

struct Shared {
    cwd: PathBuf,
    config: ModulesConfigSource,
    turns: Serializer,
    /// Set by the watchers, which hold only this flag.
    dirty: Arc<AtomicBool>,
    closed: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    current: Arc<CatalogSnapshot>,
    read_at: Option<Instant>,
    watchers: Vec<Watcher>,
}

impl ModuleCatalog {
    pub fn new(cwd: PathBuf, config: ModulesConfigSource) -> Self {
        Self(Arc::new(Shared {
            cwd,
            config,
            turns: Serializer::new(),
            dirty: Arc::new(AtomicBool::new(true)),
            closed: AtomicBool::new(false),
            state: Mutex::default(),
        }))
    }

    /// Folder of the project.
    pub fn cwd(&self) -> &Path {
        &self.0.cwd
    }

    pub fn config(&self) -> ModulesConfig {
        (self.0.config)()
    }

    /// The last reading.
    pub fn current(&self) -> Arc<CatalogSnapshot> {
        Arc::clone(&self.0.state().current)
    }

    /// Reads the folders again when they or the settings changed, or always with `force`.
    pub fn refresh(&self, force: bool) -> BoxFuture<'static, Result<Arc<CatalogSnapshot>>> {
        let shared = Arc::clone(&self.0);
        self.0.turns.run(
            "module catalog",
            Box::pin(async move {
                task::blocking("read modules", Box::new(move || shared.refresh(force))).await
            }),
            &Abort::new(),
        )
    }

    /// Ends the watchers. Later readings fail.
    pub fn close(&self) {
        self.0.closed.store(true, Ordering::Relaxed);
        self.0.state().watchers.clear();
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn refresh(&self, force: bool) -> Result<Arc<CatalogSnapshot>> {
        let config = (self.config)();
        let previous = {
            let state = self.state();
            if self.closed.load(Ordering::Relaxed) {
                return Err(Error::invalid("Module catalog is closed"));
            }
            let fresh = state.read_at.is_some_and(|at| at.elapsed() < RESCAN)
                && !self.dirty.load(Ordering::Relaxed)
                && state.current.config == config;
            if fresh && !force {
                return Ok(Arc::clone(&state.current));
            }
            Arc::clone(&state.current)
        };
        self.dirty.store(false, Ordering::Relaxed);
        let read_at = Instant::now();
        let roots: Vec<PathBuf> = config
            .roots
            .iter()
            .map(|root| paths::resolve_from(&self.cwd, Path::new(root)))
            .collect();
        let mut errors = Vec::new();
        let folders = self.folders(&config, &roots, &mut errors);
        let modules = read_all(&folders, &config, &mut errors);
        let views = |modules: &ModuleMap| -> Vec<ModuleView> {
            modules.values().map(|module| module.view.clone()).collect()
        };
        let changed = views(&modules) != views(&previous.modules) || errors != previous.errors;
        let revision = previous.revision + u64::from(changed);
        let current = Arc::new(CatalogSnapshot {
            revision,
            modules,
            errors,
            config,
        });
        let watchers = self.watch(folders.into_iter().chain(roots));
        let mut state = self.state();
        state.current = Arc::clone(&current);
        state.read_at = Some(read_at);
        if !self.closed.load(Ordering::Relaxed) {
            state.watchers = watchers;
        }
        Ok(current)
    }

    /// The folders that hold a module each, sorted.
    fn folders(
        &self,
        config: &ModulesConfig,
        roots: &[PathBuf],
        errors: &mut Vec<ModuleError>,
    ) -> Vec<PathBuf> {
        let dirs = config.dirs.iter();
        let mut folders: HashSet<PathBuf> = dirs
            .map(|dir| paths::resolve_from(&self.cwd, Path::new(dir)))
            .collect();
        for root in roots {
            let entries = match std::fs::read_dir(root) {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => {
                    errors.push(failure(root, &Error::file("read", root, error)));
                    continue;
                }
            };
            for entry in entries.flatten() {
                let path = entry.path();
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => {
                        folders.insert(path);
                    }
                    Ok(kind) if kind.is_symlink() => {
                        let text = "Symlink module directories are not supported";
                        errors.push(failure(&path, &Error::invalid(text)));
                    }
                    _ => {}
                }
            }
        }
        let mut folders: Vec<PathBuf> = folders.into_iter().collect();
        folders.sort_by_cached_key(|path| text(path).encode_utf16().collect::<Vec<_>>());
        folders
    }

    /// Watches each path, or the nearest folder above one that does not exist yet.
    fn watch(&self, paths: impl Iterator<Item = PathBuf>) -> Vec<Watcher> {
        let unique: HashSet<PathBuf> = paths.collect();
        let watched = unique.iter().filter_map(|path| {
            let target = path.ancestors().find(|folder| folder.exists())?;
            let awaited = path.strip_prefix(target).ok()?.components().next();
            let awaited = awaited.map(|part| part.as_os_str().to_string_lossy().into_owned());
            let dirty = Arc::clone(&self.dirty);
            let on_change = move |name: Option<String>| {
                let about = match (&awaited, &name) {
                    (Some(awaited), Some(name)) => name.split('/').next() == Some(awaited),
                    _ => true,
                };
                if about {
                    dirty.store(true, Ordering::Relaxed);
                }
            };
            watch_path(target, target == path, Box::new(on_change))
        });
        watched.collect()
    }
}

/// Paths are compared with those of the settings, which are text.
pub(crate) fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn failure(path: &Path, error: &Error) -> ModuleError {
    ModuleError {
        path: text(path),
        message: error.message.clone(),
    }
}

fn read_all(
    folders: &[PathBuf],
    config: &ModulesConfig,
    errors: &mut Vec<ModuleError>,
) -> ModuleMap {
    let mut modules = ModuleMap::new();
    let mut collisions = HashSet::new();
    for path in folders {
        let package = match read_module(path) {
            Ok(package) => package,
            Err(error) => {
                errors.push(failure(path, &error));
                continue;
            }
        };
        let name = package.manifest.name.clone();
        if modules.contains_key(&name) || collisions.contains(&name) {
            let error = Error::invalid(format!("Duplicate module name: {name}"));
            errors.push(failure(path, &error));
            modules.shift_remove(&name);
            collisions.insert(name);
            continue;
        }
        let view = view(&package, config);
        modules.insert(name, CatalogModule { package, view });
    }
    modules
}

fn view(package: &ModulePackage, config: &ModulesConfig) -> ModuleView {
    let manifest = &package.manifest;
    let path = text(&package.path);
    let development = config.development.contains(&path);
    let trusted = development || config.trusted.get(&path) == Some(&package.revision);
    let hooks = HookName::ALL
        .iter()
        .map(|&event| manifest.hooks.get(event).len());
    ModuleView {
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        capabilities: manifest.capabilities.clone(),
        revision: package.revision.clone(),
        trusted,
        enabled: config.enabled && trusted && !config.disabled.contains(&path),
        development,
        interface_enabled: config.interfaces.contains(&path),
        requires: manifest.requires.clone(),
        platform_scope: manifest.platform.as_ref().map(|platform| platform.scope),
        contributions: ModuleContributions {
            instructions: manifest.instructions.len() as u64,
            resources: manifest.resources.len() as u64,
            servers: manifest.server_count() as u64,
            hooks: hooks.sum::<usize>() as u64,
            surfaces: manifest.surfaces.len() as u64,
            styles: manifest.styles.len() as u64,
        },
        path,
    }
}
