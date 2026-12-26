//! The requests to the helper that still run, for what it asks and tells about them.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::js::Peer;
use fl_base::{Abort, Error, Result};
use fl_browser_vault::UsableLogin;
use serde_json::Value;

use crate::helper::plain;
use crate::logins::Approve;

/// Shows that a call waiting for the person is not stuck.
pub type Alive = Arc<dyn Fn() + Send + Sync>;

pub(crate) struct Call {
    pub session_id: String,
    /// Profile of the chat's browser.
    pub profile: String,
    pub signal: Abort,
    pub alive: Option<Alive>,
    pub approve: Option<Approve>,
    pub logins: Mutex<Offered>,
}

/// The logins that this call may be given, and the site they are for.
#[derive(Default)]
pub(crate) struct Offered {
    pub site: String,
    pub logins: Vec<UsableLogin>,
    /// Ids of those that the person lets this chat use.
    pub approved: HashSet<String>,
}

impl Call {
    pub fn offered(&self) -> MutexGuard<'_, Offered> {
        self.logins.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
pub(crate) struct Calls(Mutex<HashMap<u64, Arc<Call>>>);

/// Forgets the call when its request ends, however it ends.
struct Running<'a>(&'a Calls, u64);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.all().remove(&self.1);
    }
}

impl Calls {
    fn all(&self) -> MutexGuard<'_, HashMap<u64, Arc<Call>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, id: u64) -> Option<Arc<Call>> {
        self.all().get(&id).cloned()
    }

    pub fn is_busy(&self, session_id: &str) -> bool {
        let all = self.all();
        all.values().any(|call| call.session_id == session_id)
    }

    /// The call a request of the helper names.
    pub fn named(&self, id: Option<u64>) -> Result<Arc<Call>> {
        id.and_then(|id| self.get(id))
            .ok_or_else(|| Error::invalid("This browser call has ended."))
    }

    pub async fn request(
        &self,
        peer: &Arc<Peer>,
        call: Call,
        method: &str,
        params: Value,
    ) -> Result<Value> {
        let id = peer.next_id();
        let signal = call.signal.clone();
        self.all().insert(id, Arc::new(call));
        let _running = Running(self, id);
        let answer = peer.request(id, method, params, &signal).await;
        answer.map_err(|error| plain(peer, error))
    }
}
