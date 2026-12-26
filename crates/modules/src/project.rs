//! Services of modules for the whole project. They load before any chat, so they can hold its
//! journal.

use std::sync::{Arc, Mutex, MutexGuard};

use fl_base::{Abort, BoxFuture, Error, Result, Serializer};
use fl_ports::{ServiceLayer, Services};
use fl_proto::module_marketplace::PlatformScope;
use indexmap::IndexMap;

use crate::catalog::{CatalogModule, CatalogSnapshot, ModuleCatalog};
use crate::generation::copy;
use crate::lock;
use crate::platform::{PlatformInput, PlatformLayer, PlatformReport, open_platform};
use crate::resolve::{kept, resolve_modules, still_trusted};
use crate::runtime::Trusted;

/// Checks layers against those of the open conversations.
type Validate = Box<dyn Fn(Vec<Arc<dyn ServiceLayer>>) -> Result<()> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct ProjectPlatforms(Arc<Inner>);

struct Inner {
    catalog: ModuleCatalog,
    trusted: Trusted,
    report: PlatformReport,
    validate: Validate,
    turns: Serializer,
    state: Mutex<State>,
}

#[derive(Clone)]
struct Platform {
    module: CatalogModule,
    layer: PlatformLayer,
}

#[derive(Default)]
struct State {
    active: IndexMap<String, Platform>,
    /// Every module of the last plan that worked, also those without services.
    plan: Vec<CatalogModule>,
    /// Catalog revision whose services failed to load. It is not tried again.
    failed: Option<u64>,
    error: Option<String>,
}

impl ProjectPlatforms {
    pub fn new(
        catalog: ModuleCatalog,
        trusted: Trusted,
        report: PlatformReport,
        validate: Validate,
    ) -> Self {
        let (turns, state) = (Serializer::new(), Mutex::default());
        Self(Arc::new(Inner {
            catalog,
            trusted,
            report,
            validate,
            turns,
            state,
        }))
    }

    /// Why the services of now are not those of the module folders.
    pub fn error(&self) -> Option<String> {
        self.0.state().error.clone()
    }

    /// The loaded services of enabled modules, in the order they apply.
    pub fn layers(&self) -> Vec<Arc<dyn ServiceLayer>> {
        if !(self.0.trusted)() {
            return Vec::new();
        }
        let catalog = self.0.catalog.current();
        let state = self.0.state();
        let active = state
            .active
            .iter()
            .filter(|(name, _)| enabled(&catalog, name));
        active
            .map(|(_, platform)| Arc::new(platform.layer.clone()) as Arc<dyn ServiceLayer>)
            .collect()
    }

    /// Loads the services of the project in the revisions of now. `services` is what they reach
    /// outside of a call. A failure keeps those that worked and shows in `error`.
    pub fn prepare(
        &self,
        services: Arc<dyn Services>,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<()>> {
        let (inner, stop) = (Arc::clone(&self.0), signal.clone());
        let work = Box::pin(async move { inner.prepare(services, &stop).await });
        self.0.turns.run("prepare project services", work, signal)
    }

    pub fn close(&self) -> BoxFuture<'static, ()> {
        let inner = Arc::clone(&self.0);
        let work = Box::pin(async move {
            let active = std::mem::take(&mut inner.state().active);
            retire(active.into_values().rev()).await;
            Ok(())
        });
        let closed = self
            .0
            .turns
            .run("close project services", work, &Abort::new());
        Box::pin(async move { drop(closed.await) })
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    async fn prepare(&self, services: Arc<dyn Services>, signal: &Abort) -> Result<()> {
        let catalog = self.catalog.refresh(false).await?;
        let trusted = (self.trusted)();
        // Revoked trust wins over keeping a revision that worked.
        self.keep(|name| trusted && enabled(&catalog, name)).await;
        if !trusted || self.state().failed == Some(catalog.revision) {
            return Ok(());
        }
        let mut created = Vec::new();
        match self.load(&catalog, services, signal, &mut created).await {
            Ok((plan, next)) => {
                let previous = {
                    let mut state = self.state();
                    state.plan = plan;
                    state.error = None;
                    std::mem::replace(&mut state.active, next.clone())
                };
                let replaced = previous.into_iter().filter(|(name, platform)| {
                    !next.get(name).is_some_and(|kept| {
                        kept.module.package.revision == platform.module.package.revision
                            && platform.layer.is_alive()
                    })
                });
                retire(replaced.map(|(_, platform)| platform)).await;
            }
            Err(error) => {
                retire(created.into_iter().rev()).await;
                signal.check()?;
                let (safe, names) = {
                    let mut state = self.state();
                    state.failed = Some(catalog.revision);
                    state.error = Some(error.message);
                    let names: Vec<String> = state.active.keys().cloned().collect();
                    (still_trusted(state.plan.iter(), &catalog), names)
                };
                let keep = kept(&safe, &catalog, &names)?;
                self.keep(|name| keep.contains(name)).await;
            }
        }
        Ok(())
    }

    async fn load(
        &self,
        catalog: &CatalogSnapshot,
        services: Arc<dyn Services>,
        signal: &Abort,
        created: &mut Vec<Platform>,
    ) -> Result<(Vec<CatalogModule>, IndexMap<String, Platform>)> {
        let scope = |module: &CatalogModule| {
            module
                .package
                .manifest
                .platform
                .as_ref()
                .map(|platform| platform.scope)
        };
        let roots = catalog
            .modules
            .values()
            .filter(|module| module.view.enabled && scope(module) == Some(PlatformScope::Project));
        let roots: Vec<String> = roots
            .map(|module| module.package.manifest.name.clone())
            .collect();
        let plan = resolve_modules(&catalog.modules, &catalog.config, &roots)?;
        let mut next = IndexMap::new();
        for module in &plan {
            let name = module.package.manifest.name.clone();
            match scope(module) {
                None => continue,
                Some(PlatformScope::Project) => {}
                Some(PlatformScope::Session) => {
                    let text = format!("Project service cannot depend on session platform {name}");
                    return Err(Error::invalid(text));
                }
            }
            let active = self.state().active.get(&name).cloned();
            let reusable = active.filter(|platform| {
                platform.module.package.revision == module.package.revision
                    && platform.layer.is_alive()
            });
            let platform = match reusable {
                Some(platform) => platform,
                None => {
                    let platform = self.open(module, Arc::clone(&services), signal).await?;
                    created.push(platform.clone());
                    platform
                }
            };
            next.insert(name, platform);
        }
        let layers = next
            .values()
            .map(|platform| Arc::new(platform.layer.clone()) as Arc<dyn ServiceLayer>);
        (self.validate)(layers.collect())?;
        signal.check()?;
        Ok((plan, next))
    }

    async fn open(
        &self,
        module: &CatalogModule,
        services: Arc<dyn Services>,
        signal: &Abort,
    ) -> Result<Platform> {
        let cwd = self.catalog.cwd();
        let input = PlatformInput {
            module: &module.package,
            files: copy(cwd, module).await?,
            workspace: cwd,
            session_id: None,
            services,
            report: Arc::clone(&self.report),
        };
        let layer = open_platform(input, signal).await?;
        Ok(Platform {
            module: module.clone(),
            layer,
        })
    }

    /// Unloads the services of all other modules, the last loaded first.
    async fn keep(&self, keep: impl Fn(&str) -> bool) {
        let removed = {
            let mut state = self.state();
            let active = std::mem::take(&mut state.active);
            let (kept, removed): (IndexMap<_, _>, IndexMap<_, _>) =
                active.into_iter().partition(|(name, _)| keep(name));
            state.active = kept;
            removed
        };
        retire(removed.into_values().rev()).await;
    }
}

fn enabled(catalog: &CatalogSnapshot, name: &str) -> bool {
    catalog
        .modules
        .get(name)
        .is_some_and(|module| module.view.enabled)
}

async fn retire(platforms: impl Iterator<Item = Platform>) {
    for platform in platforms {
        platform.layer.retire().await;
    }
}
