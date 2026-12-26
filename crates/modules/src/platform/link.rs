//! A module at the other end of a helper: its running calls and what they carry besides the
//! messages. `docs/RUST-JS-HOST.md` has the messages.

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard};

use fl_base::js::{Answer, Peer, Request, Service};
use fl_base::{BoxFuture, Code, Error, Result};
use fl_ports::{OnRateLimit, ServiceReply, Services};
use serde_json::Value;

use super::calls::ActiveCall;
use crate::lock;

/// Code of an error that a module threw.
pub const MODULE_FAILED: Code = Code::new("module_failed");

pub(super) struct Link {
    pub owner: String,
    /// The services that a module reaches outside of a call.
    pub services: Arc<dyn Services>,
    peer: Arc<Peer>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    calls: HashMap<u64, Arc<ActiveCall>>,
    /// Who hears of the rate limits of a provider that a module brought.
    rate_limits: HashMap<u64, OnRateLimit>,
}

impl Deref for Link {
    type Target = Arc<Peer>;

    fn deref(&self) -> &Self::Target {
        &self.peer
    }
}

impl Link {
    pub fn new(owner: String, services: Arc<dyn Services>, peer: Arc<Peer>) -> Arc<Self> {
        let link = Arc::new(Self {
            owner,
            services,
            peer,
            state: Mutex::default(),
        });
        let service: Arc<dyn Service> = link.clone();
        link.peer.serve_with(Arc::downgrade(&service));
        link
    }

    pub fn call(&self, id: u64) -> Option<Arc<ActiveCall>> {
        self.state().calls.get(&id).cloned()
    }

    pub fn add_call(&self, id: u64, call: Arc<ActiveCall>) {
        self.state().calls.insert(id, call);
    }

    pub fn set_rate_limit(&self, id: u64, told: OnRateLimit) {
        self.state().rate_limits.insert(id, told);
    }

    pub fn rate_limit(&self, id: u64) -> Option<OnRateLimit> {
        self.state().rate_limits.get(&id).cloned()
    }

    /// Forgets a request that ended, with the streams that the module left open during it.
    pub fn forget(&self, id: u64) {
        let mut state = self.state();
        state.rate_limits.remove(&id);
        let call = state.calls.remove(&id);
        drop(state);
        drop(call);
        self.peer.forget(id);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }
}

impl Service for Link {
    fn answer(self: Arc<Self>, request: Request) -> BoxFuture<'static, Result<Answer>> {
        Box::pin(async move {
            Ok(match self.serve(request).await? {
                ServiceReply::Value(value) => Answer::Value(value),
                ServiceReply::Stream(stream) => Answer::Stream(stream),
            })
        })
    }

    fn notified(&self, method: &str, params: Value) {
        self.told(method, params);
    }

    fn stopped(&self, call: u64) -> Option<Error> {
        self.call(call).and_then(|call| call.signal.reason())
    }
}
