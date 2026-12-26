//! Loading and unloading: a change happens as a whole or not at all.

use std::sync::Arc;

use fl_base::{Abort, Error, Result, prompt, utf16};
use fl_ports::{HarnessService, ServiceLayer};

use super::{Active, Inner};
use crate::catalog::{CatalogModule, CatalogSnapshot};
use crate::generation::{GenerationHost, ModuleGeneration};
use crate::resolve::resolve_modules;
use crate::runtime::RuntimeInner;
use crate::session_state;

impl Inner {
    /// Loads `roots` with what they require in the place of the active modules. Nothing changes
    /// when one of them fails. `save` is written down before the change takes effect.
    pub(super) async fn replace(
        &self,
        runtime: &Arc<RuntimeInner>,
        catalog: &CatalogSnapshot,
        roots: &[String],
        signal: &Abort,
        save: Option<Vec<String>>,
    ) -> Result<()> {
        let plan = resolve_modules(&catalog.modules, &catalog.config, roots)?;
        let mut created = Vec::new();
        match self
            .load(runtime, catalog, plan, signal, save, &mut created)
            .await
        {
            Ok(next) => {
                let previous = std::mem::replace(&mut self.state().active, next.clone());
                let replaced = previous.into_iter().filter(|(name, generation)| {
                    !next
                        .get(name)
                        .is_some_and(|kept| Arc::ptr_eq(kept, generation))
                });
                retire(replaced.map(|(_, generation)| generation)).await;
                Ok(())
            }
            Err(error) => {
                retire(created.into_iter()).await;
                Err(error)
            }
        }
    }

    async fn load(
        &self,
        runtime: &Arc<RuntimeInner>,
        catalog: &CatalogSnapshot,
        plan: Vec<CatalogModule>,
        signal: &Abort,
        save: Option<Vec<String>>,
        created: &mut Vec<Arc<ModuleGeneration>>,
    ) -> Result<Active> {
        let host = GenerationHost {
            cwd: runtime.catalog.cwd(),
            session_id: &self.session_id,
            servers: &*runtime.servers,
            services: runtime.services(Some(&self.session_id)),
            report: Arc::clone(&runtime.report),
        };
        let mut next = Active::new();
        for module in plan {
            signal.check()?;
            let name = module.package.manifest.name.clone();
            let active = self.state().active.get(&name).cloned();
            let generation = match active.filter(|generation| generation.serves(&module)) {
                Some(generation) => generation,
                None => {
                    let opened = ModuleGeneration::open(&host, module, signal).await?;
                    let opened = Arc::new(opened);
                    created.push(Arc::clone(&opened));
                    opened
                }
            };
            next.insert(name, generation);
        }
        let layers: Vec<Arc<dyn ServiceLayer>> = next
            .values()
            .filter_map(|generation| generation.layer())
            .collect();
        let journal = HarnessService::Storage.as_str();
        let mut registrations = layers.iter().flat_map(|layer| layer.registrations());
        if registrations.any(|registration| registration.id == journal) {
            return Err(Error::invalid(
                "Journal storage requires platform.scope project",
            ));
        }
        runtime.validate(runtime.project.layers().into_iter().chain(layers).collect())?;
        let texts = next
            .values()
            .map(|generation| utf16::len(&generation.text()));
        let size = utf16::len(&prompt!("modules-active.md")) + texts.sum::<usize>();
        let budget = catalog.config.context_characters;
        if size as u64 > budget {
            return Err(Error::invalid(format!(
                "Module instructions exceed the {budget} character session budget. Move detailed guides to resources."
            )));
        }
        signal.check()?;
        if let Some(requested) = save {
            session_state::save(host.cwd, &self.session_id, requested, signal).await?;
        }
        Ok(next)
    }
}

pub(super) async fn retire(generations: impl Iterator<Item = Arc<ModuleGeneration>>) {
    let retired = generations.map(|generation| generation.retire());
    futures_util::future::join_all(retired).await;
}
