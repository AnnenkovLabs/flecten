//! What the user does with modules: installing, trusting, switching on and removing them.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result, Serializer, paths, task};
use fl_config::ModulesConfig;
use fl_ports::{ConfigHost, ModuleServersPort, ServicesFactory};
use fl_proto::module_marketplace::{MarketplaceAction, MarketplaceState};
use fl_proto::modules::{ModuleChange, ModuleState};

use crate::catalog::{CatalogModule, ModuleCatalog, text};
use crate::install::{Published, install_module, managed_dir, publish_module, set_aside};
use crate::marketplace::ModuleMarketplace;
use crate::package::{ModulePackage, read_module};
use crate::runtime::{ModuleRuntime, ModuleRuntimeOptions, Trusted};

/// What the modules of a workspace need from the app.
pub struct ModuleServiceOptions {
    pub host: Arc<dyn ConfigHost>,
    pub trusted: Trusted,
    pub servers: Arc<dyn ModuleServersPort>,
    pub services: ServicesFactory,
}

/// The modules of a workspace. Changes run one after the other.
#[derive(Clone)]
pub struct ModuleService(Arc<Inner>);

struct Inner {
    host: Arc<dyn ConfigHost>,
    runtime: ModuleRuntime,
    marketplace: ModuleMarketplace,
    changes: Serializer,
}

/// A change of the section of the settings.
type Edit = Box<dyn FnOnce(&mut ModulesConfig) + Send>;

impl ModuleService {
    pub fn new(options: ModuleServiceOptions) -> Self {
        let ModuleServiceOptions {
            host,
            trusted,
            servers,
            services,
        } = options;
        let settings = Arc::clone(&host);
        let catalog = ModuleCatalog::new(
            host.cwd(),
            Arc::new(move || settings.config().modules.clone().unwrap_or_default()),
        );
        let runtime = ModuleRuntime::new(ModuleRuntimeOptions {
            catalog,
            trusted,
            servers,
            services,
        });
        let (marketplace, changes) = (ModuleMarketplace::default(), Serializer::new());
        Self(Arc::new(Inner {
            host,
            runtime,
            marketplace,
            changes,
        }))
    }

    pub fn runtime(&self) -> &ModuleRuntime {
        &self.0.runtime
    }

    /// Changes the modules of the settings and gives the new state.
    pub fn change(&self, change: ModuleChange) -> BoxFuture<'static, Result<ModuleState>> {
        let inner = Arc::clone(&self.0);
        let work = Box::pin(async move {
            inner.change(change).await?;
            inner.runtime.catalog().refresh(true).await?;
            inner.runtime.state(None).await
        });
        self.0.changes.run("change module", work, &Abort::new())
    }

    /// Lists the catalogs, changes which there are, or installs a module of one.
    pub fn marketplace(
        &self,
        action: MarketplaceAction,
    ) -> BoxFuture<'static, Result<(MarketplaceState, ModuleState)>> {
        let inner = Arc::clone(&self.0);
        Box::pin(async move {
            let refresh = matches!(
                action,
                MarketplaceAction::List {
                    refresh: Some(true)
                }
            );
            // A download can take minutes, so it is done before the turn: the other changes go on.
            let packages = inner.download(&action).await?;
            let turns = Arc::clone(&inner);
            let work = Box::pin(async move {
                inner.act(action, packages).await?;
                let catalog = inner.runtime.catalog().refresh(true).await?;
                let market = inner
                    .marketplace
                    .list(&catalog.config.marketplaces, refresh)
                    .await;
                Ok((market, inner.runtime.state(None).await?))
            });
            let done = turns.changes.run("module marketplace", work, &Abort::new());
            done.await
        })
    }
}

impl Inner {
    async fn commit(&self, edit: Edit) -> Result<()> {
        let change = move |config: &fl_config::HarnessConfig| {
            let mut next = config.clone();
            edit(next.modules.get_or_insert_default());
            Ok(next)
        };
        self.host.commit(Box::new(change), Vec::new()).await
    }

    /// Saves folders that were just written, or puts back what was there.
    async fn commit_installed(&self, created: Vec<Published>) -> Result<()> {
        let dirs: Vec<String> = created.iter().map(|one| text(&one.folder)).collect();
        let edit = move |section: &mut ModulesConfig| {
            for dir in dirs {
                section.disabled.retain(|known| *known != dir);
                add(&mut section.dirs, dir);
            }
        };
        let saved = self.commit(Box::new(edit)).await;
        if saved.is_err() {
            let undo = move || {
                created.iter().for_each(Published::undo);
                Ok(())
            };
            let _ = task::blocking("undo modules", Box::new(undo)).await;
        }
        saved
    }

    /// What an installation brings: the module and what it requires. Nothing for other actions.
    async fn download(&self, action: &MarketplaceAction) -> Result<Vec<ModulePackage>> {
        let MarketplaceAction::Install {
            source,
            name,
            revision,
        } = action
        else {
            return Ok(Vec::new());
        };
        let catalog = self.runtime.catalog().refresh(true).await?;
        let available = self
            .marketplace
            .list(&catalog.config.marketplaces, false)
            .await
            .entries;
        if !available
            .iter()
            .any(|entry| entry.source == *source && entry.name == *name)
        {
            let text = "Module is unavailable. Reload the marketplace.";
            return Err(Error::invalid(text));
        }
        let installed: HashSet<String> = catalog.modules.keys().cloned().collect();
        self.marketplace
            .packages(source, name, revision, &installed)
            .await
    }

    async fn act(&self, action: MarketplaceAction, mut packages: Vec<ModulePackage>) -> Result<()> {
        match action {
            MarketplaceAction::List { .. } => Ok(()),
            MarketplaceAction::AddSource { url } => {
                self.marketplace.validate_source(&url).await?;
                self.commit(Box::new(|section| add(&mut section.marketplaces, url)))
                    .await
            }
            MarketplaceAction::RemoveSource { url } => {
                let edit = move |section: &mut ModulesConfig| {
                    section.marketplaces.retain(|known| *known != url);
                };
                self.commit(Box::new(edit)).await
            }
            MarketplaceAction::Install { name, .. } => {
                // Another change may have installed some of them during the download.
                let catalog = self.runtime.catalog().refresh(true).await?;
                let cwd = self.host.cwd();
                // One that lies elsewhere, such as in the repository, is not Flecten's to replace.
                if let Some(installed) = catalog.modules.get(&name)
                    && installed.package.path.parent() != Some(&managed_dir(&cwd))
                {
                    let text = "Module is already installed. Manage it in Installed.";
                    return Err(Error::invalid(text));
                }
                packages.retain(|package| {
                    let own = &package.manifest.name;
                    *own == name || !catalog.modules.contains_key(own)
                });
                let publish = move || publish_all(&cwd, &packages);
                let created = task::blocking("install modules", Box::new(publish)).await?;
                self.commit_installed(created).await
            }
        }
    }

    async fn change(&self, change: ModuleChange) -> Result<()> {
        let cwd = self.host.cwd();
        let (path, target) = match change {
            ModuleChange::Install { path } => {
                let install = move || install_module(&cwd, Path::new(&path));
                let created = task::blocking("install module", Box::new(install)).await?;
                return self.commit_installed(vec![created]).await;
            }
            ModuleChange::Remove { path } => return self.remove(&cwd, &path).await,
            ModuleChange::Trust { path, revision } => (path, Target::Trust { revision }),
            ModuleChange::Enable {
                path,
                enabled: true,
                revision,
            } => (path, Target::Enable { revision }),
            ModuleChange::Enable { path, .. } => (path, Target::Disable),
            ModuleChange::Development { path, enabled } => (path, Target::Development { enabled }),
            ModuleChange::Interface { path, enabled } => (path, Target::Interface { enabled }),
        };
        let folder = paths::resolve_from(&cwd, Path::new(&path));
        let catalog = self.runtime.catalog().refresh(true).await?;
        let installed = catalog
            .modules
            .values()
            .find(|module| module.package.path == folder);
        let installed = installed
            .cloned()
            .ok_or_else(|| Error::invalid("Module is not installed or has an invalid manifest"))?;
        let read = move || read_module(&folder);
        let current = task::blocking("read module", Box::new(read)).await?;
        self.commit(edit(target, &installed, current)?).await
    }

    async fn remove(&self, cwd: &Path, path: &str) -> Result<()> {
        let folder = paths::resolve_from(cwd, Path::new(path));
        let (base, dir) = (cwd.to_owned(), text(&folder));
        let edit = move |section: &mut ModulesConfig| {
            let own = |known: &String| *known == dir;
            section
                .dirs
                .retain(|known| text(&paths::resolve_from(&base, Path::new(known))) != dir);
            section.development.retain(|known| !own(known));
            section.interfaces.retain(|known| !own(known));
            section.trusted.shift_remove(&dir);
            add(&mut section.disabled, dir);
        };
        self.commit(Box::new(edit)).await?;
        if folder.parent() == Some(&managed_dir(cwd)) {
            let cwd = cwd.to_owned();
            let work = move || set_aside(&cwd, &folder).map(drop);
            // The module is off by now, whatever becomes of its folder.
            let _ = task::blocking("remove module", Box::new(work)).await;
        }
        Ok(())
    }
}

/// A change of a module that is there.
enum Target {
    Trust { revision: String },
    Enable { revision: Option<String> },
    Disable,
    Development { enabled: bool },
    Interface { enabled: bool },
}

/// Checks a change against the module and gives what it does to the settings. `current` is the
/// module as its folder has it now.
fn edit(target: Target, installed: &CatalogModule, current: ModulePackage) -> Result<Edit> {
    let (view, dir) = (&installed.view, text(&current.path));
    let reviewed = |revision: &str| match current.revision == revision {
        true => Ok(()),
        false => Err(Error::invalid(
            "Module changed. Review its current revision.",
        )),
    };
    Ok(match target {
        Target::Trust { revision } => {
            reviewed(&revision)?;
            Box::new(|section| {
                section.trusted.insert(dir, revision);
            })
        }
        Target::Development { enabled } => {
            if enabled && !view.trusted {
                let text = "Trust the current module before enabling development reload";
                return Err(Error::invalid(text));
            }
            let trust = (!enabled && view.development).then_some(current.revision);
            Box::new(move |section| {
                section.development.retain(|known| *known != dir);
                if let Some(revision) = trust {
                    section.trusted.insert(dir, revision);
                } else if enabled {
                    section.development.push(dir);
                }
            })
        }
        Target::Interface { enabled } => {
            if enabled && !view.enabled {
                let text = "Enable and trust the module before using its interface";
                return Err(Error::invalid(text));
            }
            Box::new(move |section| {
                section.interfaces.retain(|known| *known != dir);
                if enabled {
                    section.interfaces.push(dir);
                }
            })
        }
        Target::Enable { revision } => {
            match &revision {
                Some(revision) => reviewed(revision)?,
                None if !view.trusted => {
                    return Err(Error::invalid("Trust the module before enabling it"));
                }
                None => {}
            }
            let manifest = &current.manifest;
            let interface = !manifest.styles.is_empty() || !manifest.surfaces.is_empty();
            Box::new(move |section| {
                section.disabled.retain(|known| *known != dir);
                section.enabled = true;
                if let Some(revision) = revision {
                    if interface {
                        add(&mut section.interfaces, dir.clone());
                    }
                    section.trusted.insert(dir, revision);
                }
            })
        }
        Target::Disable => Box::new(move |section| {
            section.interfaces.retain(|known| *known != dir);
            add(&mut section.disabled, dir);
        }),
    })
}

fn add(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Writes all packages, or none.
fn publish_all(cwd: &Path, packages: &[ModulePackage]) -> Result<Vec<Published>> {
    let mut created = Vec::new();
    for package in packages {
        match publish_module(cwd, package) {
            Ok(one) => created.push(one),
            Err(error) => {
                created.iter().rev().for_each(Published::undo);
                return Err(error);
            }
        }
    }
    Ok(created)
}
