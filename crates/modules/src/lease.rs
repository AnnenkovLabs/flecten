//! Keeps something loaded while it is used.

use std::sync::{Arc, Mutex};

use fl_base::{BoxFuture, task};
use fl_ports::OnDrop;
use futures_util::FutureExt;
use futures_util::future::Shared;

use crate::lock;

type Unload = Box<dyn FnOnce() -> BoxFuture<'static, ()> + Send>;

/// Counts the users of a loaded module. Once it is retired and the last of them is gone, it is
/// unloaded, once.
#[derive(Clone)]
pub(crate) struct Leases(Arc<Mutex<State>>);

struct State {
    users: usize,
    retired: bool,
    unload: Option<Unload>,
    unloading: Option<Shared<BoxFuture<'static, ()>>>,
}

impl Leases {
    pub fn new(unload: Unload) -> Self {
        Self(Arc::new(Mutex::new(State {
            users: 0,
            retired: false,
            unload: Some(unload),
            unloading: None,
        })))
    }

    /// Keeps it loaded until the handle is dropped. Gives nothing for a retired module, unless the
    /// caller is `pinned`, which is a call inside one that still goes on.
    pub fn acquire(&self, pinned: bool) -> Option<OnDrop> {
        let mut state = lock(&self.0);
        if state.retired && !(pinned && state.users > 0) {
            return None;
        }
        state.users += 1;
        let leases = self.clone();
        Some(OnDrop::new(Box::new(move || leases.release())))
    }

    fn release(&self) {
        let mut state = lock(&self.0);
        state.users -= 1;
        let last = state.retired && state.users == 0;
        drop(state);
        if last && tokio::runtime::Handle::try_current().is_ok() {
            drop(self.retire());
        }
    }

    /// Refuses new users. Resolves when it is unloaded, or at once while somebody still uses it:
    /// the last of them unloads it then.
    pub fn retire(&self) -> BoxFuture<'static, ()> {
        let mut state = lock(&self.0);
        state.retired = true;
        if state.users > 0 {
            return Box::pin(std::future::ready(()));
        }
        if let Some(unload) = state.unload.take() {
            let work = async move {
                unload().await;
                Ok(())
            };
            let work = task::detached("unload module", Box::pin(work));
            state.unloading = Some(work.map(drop).boxed().shared());
        }
        match &state.unloading {
            Some(unloading) => Box::pin(unloading.clone()),
            None => Box::pin(std::future::ready(())),
        }
    }
}
