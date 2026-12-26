//! The modules of one conversation.

mod replace;

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use fl_base::{Abort, BoxFuture, Error, Result, Serializer, hash, prompt};
use fl_events::Message;
use fl_events::hooks::HookDefinitions;
use fl_events::module_surface::ModuleDelivery;
use fl_proto::modules::ModuleReference;
use indexmap::{IndexMap, IndexSet};

use crate::catalog::CatalogSnapshot;
use crate::generation::ModuleGeneration;
use crate::resolve::{kept, resolvable, still_trusted};
use crate::runtime::RuntimeInner;
use crate::{lock, session_state};
use replace::retire;

type Active = IndexMap<String, Arc<ModuleGeneration>>;

/// Loads and unloads the modules of a conversation, one change after the other.
#[derive(Clone)]
pub(crate) struct ModuleScope(Arc<Inner>);

struct Inner {
    session_id: String,
    runtime: Weak<RuntimeInner>,
    turns: Serializer,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    initialized: bool,
    /// Nothing was saved and no history came yet: a fork says there what its modules are.
    awaits_history: bool,
    closed: bool,
    /// Modules somebody asked for; `active` also has what they require.
    requested: Vec<String>,
    active: Active,
    /// Why modules that were asked for are not active, and what of it was delivered.
    warning: String,
    reported: String,
    /// Catalog revision whose modules failed to load. It is not tried again.
    failed: Option<u64>,
}

impl ModuleScope {
    pub fn new(session_id: String, runtime: Weak<RuntimeInner>) -> Self {
        let (turns, state) = (Serializer::new(), Mutex::default());
        Self(Arc::new(Inner {
            session_id,
            runtime,
            turns,
            state,
        }))
    }

    /// The active modules.
    pub fn generations(&self) -> Vec<Arc<ModuleGeneration>> {
        self.0.state().active.values().cloned().collect()
    }

    pub fn require(&self, name: &str) -> Result<Arc<ModuleGeneration>> {
        let active = self.0.state().active.get(name).cloned();
        active.ok_or_else(|| Error::invalid(format!("Module {name} is not active in this session")))
    }

    pub fn references(&self) -> Vec<ModuleReference> {
        self.0.references()
    }

    /// The hooks of the active modules that are still enabled.
    pub fn hooks(&self, catalog: &CatalogSnapshot) -> HookDefinitions {
        let mut hooks = HookDefinitions::new();
        for generation in self.generations() {
            let current = catalog.modules.get(generation.name());
            if !current.is_some_and(|module| module.view.enabled) {
                continue;
            }
            for (event, definitions) in &generation.hooks {
                hooks
                    .entry(*event)
                    .or_default()
                    .extend(definitions.iter().cloned());
            }
        }
        hooks
    }

    /// Loads what the conversation asked for, in the revisions of now. Modules that cannot load
    /// leave a warning for the model.
    pub fn prepare(&self, history: &[Message], signal: &Abort) -> BoxFuture<'static, Result<()>> {
        let delivered = session_state::delivered(history);
        let (inner, stop) = (Arc::clone(&self.0), signal.clone());
        let work = Box::pin(async move { inner.prepare(delivered, &stop).await });
        self.0.turns.run("prepare modules", work, signal)
    }

    /// Adds a module to the conversation or takes it out, and gives the new text for the model.
    pub fn change(
        &self,
        name: &str,
        enabled: bool,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<ModuleDelivery>> {
        let prepared = self.prepare(&[], signal);
        let (scope, name, stop) = (self.clone(), name.to_owned(), signal.clone());
        Box::pin(async move {
            prepared.await?;
            let (inner, signal) = (Arc::clone(&scope.0), stop.clone());
            let work = Box::pin(async move { inner.change(name, enabled, &signal).await });
            scope.0.turns.run("change modules", work, &stop).await
        })
    }

    /// Text for the model when its last one no longer fits.
    pub fn before_turn(
        &self,
        history: &[Message],
        signal: &Abort,
    ) -> BoxFuture<'static, Result<Option<ModuleDelivery>>> {
        let last = session_state::last_references(history).map(<[_]>::to_vec);
        let prepared = self.prepare(history, signal);
        let inner = Arc::clone(&self.0);
        Box::pin(async move {
            prepared.await?;
            let references = inner.references();
            let stale = match last {
                Some(last) => last != references,
                None => !references.is_empty(),
            };
            {
                let mut state = inner.state();
                if !stale && state.reported == state.warning {
                    return Ok(None);
                }
                state.reported = state.warning.clone();
            }
            Ok(Some(inner.delivery()))
        })
    }

    /// Unloads everything; the conversation cannot load modules again.
    pub fn close(&self) -> BoxFuture<'static, ()> {
        self.0.state().closed = true;
        let inner = Arc::clone(&self.0);
        let work = Box::pin(async move {
            let active = std::mem::take(&mut inner.state().active);
            retire(active.into_values()).await;
            Ok(())
        });
        let closed = self.0.turns.run("close modules", work, &Abort::new());
        Box::pin(async move { drop(closed.await) })
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn runtime(&self) -> Result<Arc<RuntimeInner>> {
        self.runtime.upgrade().ok_or_else(closed)
    }

    fn references(&self) -> Vec<ModuleReference> {
        let (requested, active) = {
            let state = self.state();
            (state.requested.clone(), state.active.clone())
        };
        let references = active
            .into_iter()
            .map(|(name, generation)| ModuleReference {
                requested: requested.contains(&name),
                revision: generation.module.package.revision.clone(),
                context_revision: Some(hash::sha256_hex(generation.text().as_bytes())),
                name,
            });
        references.collect()
    }

    fn delivery(&self) -> ModuleDelivery {
        let (warning, active) = {
            let state = self.state();
            (state.warning.clone(), state.active.clone())
        };
        let mut parts = vec![prompt!("modules-active.md", trim).into_owned()];
        if !warning.is_empty() {
            parts.push(format!("## Unavailable modules\n\n{warning}"));
        }
        parts.extend(active.values().map(|generation| generation.text()));
        ModuleDelivery {
            text: parts.join("\n\n"),
            references: self.references(),
        }
    }

    async fn prepare(&self, delivered: Option<Vec<String>>, signal: &Abort) -> Result<()> {
        let runtime = self.runtime()?;
        let (restoring, awaiting, mut requested) = {
            let state = self.state();
            if state.closed {
                return Err(closed());
            }
            (
                !state.initialized,
                state.awaits_history,
                state.requested.clone(),
            )
        };
        let cwd = runtime.catalog.cwd();
        if restoring {
            let saved = session_state::load(cwd.to_owned(), self.session_id.clone()).await?;
            self.state().awaits_history = saved.is_none() && delivered.is_none();
            requested = saved.or(delivered).unwrap_or_default();
        } else if let Some(delivered) = delivered.filter(|_| awaiting) {
            let changed = std::mem::take(&mut requested);
            let all: IndexSet<String> = delivered.into_iter().chain(changed.clone()).collect();
            requested = all.into_iter().collect();
            if !changed.is_empty() && changed != requested {
                session_state::save(cwd, &self.session_id, requested.clone(), signal).await?;
            }
            self.state().awaits_history = false;
        }
        self.state().requested = requested.clone();
        // A reopened chat can be faster than the watcher of a package that changed.
        let catalog = runtime
            .catalog
            .refresh(restoring && !requested.is_empty())
            .await?;
        {
            let mut state = self.state();
            state.initialized = true;
            if state.failed == Some(catalog.revision) {
                return Ok(());
            }
        }
        let (available, mut warnings) = resolvable(&catalog.modules, &catalog.config, &requested);
        if let Err(error) = self
            .replace(&runtime, &catalog, &available, signal, None)
            .await
        {
            signal.check()?;
            self.roll_back(&catalog, &available).await?;
            warnings.push(error.message);
        }
        self.state().warning = warnings.join("\n");
        Ok(())
    }

    /// Keeps the modules that worked before the failed change, as far as they are still trusted.
    async fn roll_back(&self, catalog: &CatalogSnapshot, available: &[String]) -> Result<()> {
        let active = self.state().active.clone();
        let loaded = active.values().map(|generation| &generation.module);
        let safe = still_trusted(loaded, catalog);
        let keep = kept(&safe, catalog, available)?;
        let removed = {
            let mut state = self.state();
            let (kept, removed): (Active, Active) = active
                .into_iter()
                .partition(|(name, _)| keep.contains(name));
            state.active = kept;
            state.failed = Some(catalog.revision);
            removed
        };
        retire(removed.into_values()).await;
        Ok(())
    }

    async fn change(&self, name: String, enabled: bool, signal: &Abort) -> Result<ModuleDelivery> {
        let runtime = self.runtime()?;
        let (mut requested, needed) = {
            let state = self.state();
            let needed = state.active.contains_key(&name) && !state.requested.contains(&name);
            (state.requested.clone(), needed)
        };
        if !enabled && needed {
            let text = format!(
                "Module {name} is required by an active module. Deactivate its dependent module first."
            );
            return Err(Error::invalid(text));
        }
        requested.retain(|known| *known != name || enabled);
        let catalog = runtime.catalog.current();
        // Modules that are gone or switched off stay on the list and do not block this change.
        let others: Vec<String> = requested
            .iter()
            .filter(|known| **known != name)
            .cloned()
            .collect();
        let (mut roots, warnings) = resolvable(&catalog.modules, &catalog.config, &others);
        if enabled {
            if !requested.contains(&name) {
                requested.push(name.clone());
            }
            roots.push(name);
        }
        let saved = Some(requested.clone());
        self.replace(&runtime, &catalog, &roots, signal, saved)
            .await?;
        {
            let mut state = self.state();
            state.requested = requested;
            state.warning = warnings.join("\n");
            state.failed = None;
        }
        Ok(self.delivery())
    }
}

fn closed() -> Error {
    Error::invalid("Module session is closed")
}
