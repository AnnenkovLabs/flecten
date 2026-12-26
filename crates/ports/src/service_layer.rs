//! The layer of one module: what it registered and how long its code has to stay loaded.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{BoxFuture, Error, Result};
use futures_util::future::{FutureExt, Shared};

use crate::{OnDrop, ServiceLayer, ServiceRegistration};

/// Unloads a module.
pub type LayerCleanup = Box<dyn FnOnce() -> BoxFuture<'static, Result<()>> + Send>;

/// Told when unloading a module failed.
pub type LayerReport = Arc<dyn Fn(Error) + Send + Sync>;

#[derive(Default)]
struct State {
    registrations: Vec<ServiceRegistration>,
    requirements: BTreeMap<String, String>,
    users: usize,
    sealed: bool,
    retired: bool,
    cleanup: Option<LayerCleanup>,
    finished: Option<Shared<BoxFuture<'static, ()>>>,
}

struct Inner {
    owner: String,
    report: Option<LayerReport>,
    state: Mutex<State>,
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs the cleanup once no call uses a retired module; the same future for every caller.
    fn finish(self: &Arc<Self>) -> Option<Shared<BoxFuture<'static, ()>>> {
        let mut state = self.state();
        if !state.retired || state.users > 0 {
            return None;
        }
        if let Some(cleanup) = state.cleanup.take() {
            let report = self.report.clone();
            let done =
                fl_base::task::detached("module cleanup", Box::pin(async move { cleanup().await }));
            let finished: BoxFuture<'static, ()> = Box::pin(async move {
                if let (Err(error), Some(report)) = (done.await, report) {
                    report(error);
                }
            });
            state.finished = Some(finished.shared());
        }
        state.finished.clone()
    }
}

/// A `ServiceLayer` that counts its users and unloads after the last one of a retired module.
#[derive(Clone)]
pub struct ModuleLayer(Arc<Inner>);

impl ModuleLayer {
    pub fn new(owner: String, cleanup: LayerCleanup, report: Option<LayerReport>) -> Self {
        let state = State {
            cleanup: Some(cleanup),
            ..State::default()
        };
        Self(Arc::new(Inner {
            owner,
            report,
            state: Mutex::new(state),
        }))
    }

    /// Adds a service; refused once the layer is sealed or retired.
    pub fn register(&self, registration: ServiceRegistration) -> Result<()> {
        let length = fl_base::utf16::len(&registration.id);
        if !(1..=200).contains(&length) {
            return Err(Error::invalid("A service id has 1 to 200 characters"));
        }
        let mut state = self.0.state();
        if state.retired || state.sealed {
            return Err(Error::invalid(format!(
                "Service owner {} no longer accepts registrations",
                self.0.owner
            )));
        }
        state.registrations.push(registration);
        Ok(())
    }

    /// Notes a service the module needs from others.
    pub fn require(&self, id: String, signature: String) {
        self.0.state().requirements.insert(id, signature);
    }

    /// Ends registration.
    pub fn seal(&self) {
        self.0.state().sealed = true;
    }

    /// Takes the module out of use. Resolves once it is unloaded, or at once while calls still run.
    pub fn retire(&self) -> BoxFuture<'static, ()> {
        self.0.state().retired = true;
        match self.0.finish() {
            Some(finished) => Box::pin(finished),
            None => Box::pin(std::future::ready(())),
        }
    }
}

impl ServiceLayer for ModuleLayer {
    fn owner(&self) -> &str {
        &self.0.owner
    }

    fn registrations(&self) -> Vec<ServiceRegistration> {
        self.0.state().registrations.clone()
    }

    fn requirements(&self) -> BTreeMap<String, String> {
        self.0.state().requirements.clone()
    }

    fn acquire(&self, pinned: bool) -> Result<OnDrop> {
        let mut state = self.0.state();
        if state.retired && (!pinned || state.users == 0) {
            return Err(Error::invalid(format!(
                "Service owner {} was unloaded",
                self.0.owner
            )));
        }
        state.users += 1;
        let inner = Arc::clone(&self.0);
        Ok(OnDrop::new(Box::new(move || {
            inner.state().users -= 1;
            // The cleanup needs a runtime; without one the process is ending anyway.
            if tokio::runtime::Handle::try_current().is_ok() {
                inner.finish();
            }
        })))
    }
}
